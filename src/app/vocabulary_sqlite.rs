//! Read KOReader Vocabulary Builder databases without migrating or writing to the source.
use super::vocabulary::Entry;
use rusqlite::{Connection, config::DbConfig, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub(super) const MAX_SOURCE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_WORDS: i64 = 50_000;
const MAX_SCHEMA_VERSION: i64 = 20240905;
const MAX_LABEL_BYTES: usize = 16 * 1024;
const MAX_TITLE_BYTES: usize = 512;
const MAX_TIMESTAMP: i64 = 253_402_300_799;

#[derive(Clone, Debug, Default)]
pub(super) struct Records {
    pub(super) words: Vec<(String, Entry)>,
    pub(super) books: BTreeSet<String>,
    pub(super) excluded_books: BTreeSet<String>,
    pub(super) source_duplicates: usize,
    pub(super) schema_version: i64,
}

pub(super) fn read(mut bytes: Vec<u8>) -> io::Result<Records> {
    if bytes.len() as u64 > MAX_SOURCE_BYTES
        || bytes.len() < 100
        || !bytes.starts_with(b"SQLite format 3\0")
    {
        return Err(invalid_database());
    }
    // Open a private in-memory snapshot. Do not let SQLite repair or migrate the selected file.
    match &mut bytes[18..20] {
        [1, 1] => {}
        header @ [2, 2] => header.fill(1),
        _ => return Err(invalid_database()),
    }
    let mut db = Connection::open_in_memory().map_err(db_error)?;
    db.deserialize_read_exact("main", bytes.as_slice(), bytes.len(), true)
        .map_err(db_error)?;
    drop(bytes);
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .map_err(db_error)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)
        .map_err(db_error)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")
        .map_err(db_error)?;
    let mut rounds = 0;
    db.progress_handler(
        1000,
        Some(move || {
            rounds += 1;
            rounds > 5000
        }),
    );

    let version: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(db_error)?;
    if version < 0 || version > MAX_SCHEMA_VERSION {
        return Err(unsupported_schema());
    }
    let tables = table_names(&db)?;
    if !tables.contains("vocabulary") {
        return Err(invalid_database());
    }
    let vocabulary_columns = columns(&db, "vocabulary")?;
    for required in ["word", "create_time", "due_time", "review_count"] {
        if !vocabulary_columns.contains(required) {
            return Err(invalid_database());
        }
    }
    if !vocabulary_columns.contains("title_id") && !vocabulary_columns.contains("book_title") {
        return Err(invalid_database());
    }

    let mut records = Records {
        schema_version: version,
        ..Records::default()
    };
    let title_columns = if tables.contains("title") {
        columns(&db, "title")?
    } else {
        BTreeSet::new()
    };
    let title_map = read_titles(&db, &title_columns, &mut records)?;
    let title_expression = if vocabulary_columns.contains("title_id") {
        if title_columns.contains("id") && title_columns.contains("name") {
            "COALESCE((SELECT name FROM title WHERE id = vocabulary.title_id), '')".to_owned()
        } else {
            "''".to_owned()
        }
    } else {
        "COALESCE(vocabulary.book_title, '')".to_owned()
    };
    let expression = |column: &str, fallback: &str| {
        if vocabulary_columns.contains(column) {
            format!("vocabulary.{column}")
        } else {
            fallback.to_owned()
        }
    };
    let sql = format!(
        "SELECT vocabulary.word, {title_expression}, vocabulary.create_time, {}, \
         vocabulary.due_time, vocabulary.review_count, {}, {}, {}, {} \
         FROM vocabulary ORDER BY vocabulary.word, vocabulary.rowid LIMIT ?1",
        expression("review_time", "NULL"),
        expression("streak_count", "vocabulary.review_count"),
        expression("prev_context", "NULL"),
        expression("next_context", "NULL"),
        expression("highlight", "NULL"),
    );
    let mut statement = db.prepare(&sql).map_err(db_error)?;
    let mut rows = statement
        .query(params![MAX_SOURCE_WORDS + 1])
        .map_err(db_error)?;
    let mut words = BTreeMap::<String, Entry>::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        if words.len() == MAX_SOURCE_WORDS as usize {
            return Err(io::Error::other(
                "This KOReader vocabulary database exceeds the 50,000 word import limit",
            ));
        }
        let word: String = row.get(0).map_err(db_error)?;
        if !super::lookup_history::valid(&word) {
            continue;
        }
        let book: String = row.get(1).map_err(db_error)?;
        let created_at = timestamp(row.get(2).map_err(db_error)?)?;
        let reviewed_at = optional_timestamp(row.get(3).map_err(db_error)?)?;
        let due_at = timestamp(row.get(4).map_err(db_error)?)?;
        let reviews: i64 = row.get(5).map_err(db_error)?;
        let streak: Option<i64> = row.get(6).map_err(db_error)?;
        if reviews < 0 || streak.is_some_and(|value| value < 0) {
            return Err(invalid_database());
        }
        let entry = Entry {
            book: label(book, MAX_TITLE_BYTES)?,
            created_at: Some(created_at),
            reviewed_at,
            due_at: Some(due_at),
            reviews: u32::try_from(reviews).unwrap_or(u32::MAX),
            streak: u32::try_from(streak.unwrap_or(0)).unwrap_or(u32::MAX),
            before: optional_label(row.get(7).map_err(db_error)?)?,
            after: optional_label(row.get(8).map_err(db_error)?)?,
            highlight: optional_label(row.get(9).map_err(db_error)?)?,
        };
        if !entry.book.is_empty() {
            records.books.insert(entry.book.clone());
            if title_map.get(&entry.book) == Some(&false) {
                records.excluded_books.insert(entry.book.clone());
            }
        }
        match words.entry(word) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(entry);
            }
            std::collections::btree_map::Entry::Occupied(_) => {
                records.source_duplicates += 1;
            }
        }
    }
    records.words = words.into_iter().collect();
    Ok(records)
}

fn table_names(db: &Connection) -> io::Result<BTreeSet<String>> {
    let mut statement = db
        .prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'")
        .map_err(db_error)?;
    statement
        .query_map([], |row| row.get(0))
        .map_err(db_error)?
        .collect::<Result<BTreeSet<String>, _>>()
        .map_err(db_error)
}

fn columns(db: &Connection, table: &str) -> io::Result<BTreeSet<String>> {
    // Callers pass only these two fixed table names.
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = db.prepare(&sql).map_err(db_error)?;
    statement
        .query_map([], |row| row.get(1))
        .map_err(db_error)?
        .collect::<Result<BTreeSet<String>, _>>()
        .map_err(db_error)
}

fn read_titles(
    db: &Connection,
    columns: &BTreeSet<String>,
    records: &mut Records,
) -> io::Result<BTreeMap<String, bool>> {
    if !columns.contains("id") || !columns.contains("name") {
        return Ok(BTreeMap::new());
    }
    let filter = if columns.contains("filter") {
        "filter"
    } else {
        "1"
    };
    let mut statement = db
        .prepare(&format!(
            "SELECT name, {filter} FROM title ORDER BY id LIMIT 50001"
        ))
        .map_err(db_error)?;
    let mut rows = statement.query([]).map_err(db_error)?;
    let mut filters = BTreeMap::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        if records.books.len() >= MAX_SOURCE_WORDS as usize {
            return Err(io::Error::other(
                "This KOReader vocabulary database exceeds the 50,000 title import limit",
            ));
        }
        let name: Option<String> = row.get(0).map_err(db_error)?;
        let Some(name) = name else { continue };
        let name = label(name, MAX_TITLE_BYTES)?;
        if name.is_empty() {
            continue;
        }
        let included: i64 = row.get(1).map_err(db_error)?;
        records.books.insert(name.clone());
        filters.entry(name).or_insert(included != 0);
    }
    for (name, included) in &filters {
        if !included {
            records.excluded_books.insert(name.clone());
        }
    }
    Ok(filters)
}

fn timestamp(value: Option<i64>) -> io::Result<u64> {
    value
        .filter(|value| (0..=MAX_TIMESTAMP).contains(value))
        .and_then(|value| u64::try_from(value).ok())
        .ok_or_else(invalid_database)
}

fn optional_timestamp(value: Option<i64>) -> io::Result<Option<u64>> {
    value.map(|value| timestamp(Some(value))).transpose()
}

fn optional_label(value: Option<String>) -> io::Result<Option<String>> {
    value
        .map(|value| label(value, MAX_LABEL_BYTES))
        .transpose()
        .map(|value| value.filter(|text| !text.is_empty()))
}

fn label(value: String, limit: usize) -> io::Result<String> {
    let value = value.trim_matches('\0');
    if value.len() > limit || value.chars().any(char::is_control) {
        return Err(invalid_database());
    }
    Ok(value.trim().to_owned())
}

fn invalid_database() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "This is not a supported KOReader vocabulary database",
    )
}

fn unsupported_schema() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "This KOReader vocabulary database uses a newer schema",
    )
}

fn db_error(_: rusqlite::Error) -> io::Error {
    invalid_database()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);

    fn snapshot(sql: &str) -> Vec<u8> {
        let path = std::env::temp_dir().join(format!(
            "primitiveos-vocabulary-{}-{}.sqlite3",
            std::process::id(),
            NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
        ));
        let db = Connection::open(&path).unwrap();
        db.execute_batch(sql).unwrap();
        drop(db);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        bytes
    }

    #[test]
    fn current_koreader_schema_preserves_review_context_title_filters_and_virtual_titles() {
        let bytes = snapshot(
            "PRAGMA user_version=20240905;
             CREATE TABLE title(id INTEGER PRIMARY KEY, name TEXT UNIQUE, filter INTEGER NOT NULL DEFAULT 1);
             CREATE TABLE vocabulary(
               word TEXT NOT NULL UNIQUE, title_id INTEGER, create_time INTEGER NOT NULL,
               review_time INTEGER, due_time INTEGER NOT NULL, review_count INTEGER NOT NULL DEFAULT 0,
               prev_context TEXT, next_context TEXT, streak_count INTEGER NOT NULL DEFAULT 0, highlight TEXT
             );
             INSERT INTO title VALUES(1, 'Included source', 1);
             INSERT INTO title VALUES(2, 'Hidden source', 0);
             INSERT INTO title VALUES(3, 'Empty virtual source', 1);
             INSERT INTO vocabulary VALUES('abacus', 1, 100, 200, 300, 4, 'before', 'after', 3, 'selected');
             INSERT INTO vocabulary VALUES('cipher', 2, 101, NULL, 301, 0, NULL, NULL, 0, NULL);",
        );
        let imported = read(bytes).unwrap();
        assert_eq!(imported.schema_version, 20240905);
        assert_eq!(imported.words.len(), 2);
        assert!(imported.books.contains("Empty virtual source"));
        assert!(imported.books.contains("Included source"));
        assert!(imported.excluded_books.contains("Hidden source"));
        let words = imported.words.into_iter().collect::<BTreeMap<_, _>>();
        let abacus = &words["abacus"];
        assert_eq!(abacus.book, "Included source");
        assert_eq!(
            (abacus.created_at, abacus.reviewed_at, abacus.due_at),
            (Some(100), Some(200), Some(300))
        );
        assert_eq!((abacus.reviews, abacus.streak), (4, 3));
        assert_eq!(abacus.before.as_deref(), Some("before"));
        assert_eq!(abacus.after.as_deref(), Some("after"));
        assert_eq!(abacus.highlight.as_deref(), Some("selected"));
        assert_eq!(words["cipher"].reviewed_at, None);
    }

    #[test]
    fn pre_title_id_schema_reads_legacy_book_titles_and_keeps_first_duplicate_word() {
        let bytes = snapshot(
            "PRAGMA user_version=20220607;
             CREATE TABLE vocabulary(
               word TEXT NOT NULL, book_title TEXT, create_time INTEGER NOT NULL,
               review_time INTEGER, due_time INTEGER NOT NULL, review_count INTEGER NOT NULL
             );
             INSERT INTO vocabulary VALUES('word', 'First title', 100, NULL, 200, 0);
             INSERT INTO vocabulary VALUES('word', 'Second title', 101, 90, 300, 2);",
        );
        let imported = read(bytes).unwrap();
        assert_eq!(imported.schema_version, 20220607);
        assert_eq!(imported.words.len(), 1);
        assert_eq!(imported.source_duplicates, 1);
        assert_eq!(imported.words[0].0, "word");
        assert_eq!(imported.words[0].1.book, "First title");
        assert_eq!(imported.words[0].1.due_at, Some(200));
        assert!(imported.books.contains("First title"));
    }

    #[test]
    fn rejects_future_schema_and_non_sqlite_input_without_writing_source() {
        let bytes = snapshot(
            "PRAGMA user_version=20250101;
             CREATE TABLE title(id INTEGER PRIMARY KEY, name TEXT, filter INTEGER);
             CREATE TABLE vocabulary(word TEXT, title_id INTEGER, create_time INTEGER, due_time INTEGER, review_count INTEGER);",
        );
        assert!(
            read(bytes)
                .unwrap_err()
                .to_string()
                .contains("newer schema")
        );
        assert!(read(b"not a database".to_vec()).is_err());
    }
}
