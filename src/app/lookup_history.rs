use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::read_import_file;

const MAX_HISTORY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_QUERY_CHARS: usize = 128;
const MAX_BOOK_TITLE_BYTES: usize = 512;
const LAST_TIMESTAMP: i64 = 253_402_300_799; // 9999-12-31 23:59:59 UTC

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct SearchQuery {
    pub text: String,
    pub match_case: bool,
    #[serde(default)]
    pub ignore_accents: bool,
    #[serde(default)]
    pub regular_expression: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum DictionaryLookup {
    Legacy(String),
    Recorded {
        word: String,
        book_title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<i64>,
    },
}

impl DictionaryLookup {
    pub(super) fn word(&self) -> &str {
        match self {
            Self::Legacy(word) | Self::Recorded { word, .. } => word,
        }
    }

    pub(super) fn book_title(&self) -> Option<&str> {
        match self {
            Self::Legacy(_) => None,
            Self::Recorded { book_title, .. } => Some(book_title),
        }
    }

    pub(super) fn time(&self) -> Option<i64> {
        match self {
            Self::Legacy(_) => None,
            Self::Recorded { time, .. } => *time,
        }
    }

    pub(super) fn valid(&self) -> bool {
        valid(self.word())
            && self.book_title().is_none_or(|title| {
                !title.trim().is_empty()
                    && title.len() <= MAX_BOOK_TITLE_BYTES
                    && !title.chars().any(char::is_control)
            })
            && self.time().is_none_or(valid_time)
    }
}

fn valid_time(time: i64) -> bool {
    (0..=LAST_TIMESTAMP).contains(&time)
}

fn book_title(title: &str) -> String {
    let mut cleaned = String::new();
    for part in title.split_whitespace() {
        if !cleaned.is_empty() && cleaned.len() < MAX_BOOK_TITLE_BYTES {
            cleaned.push(' ');
        }
        for ch in part.chars().filter(|ch| !ch.is_control()) {
            if cleaned.len() + ch.len_utf8() > MAX_BOOK_TITLE_BYTES {
                return cleaned.trim_end().to_owned();
            }
            cleaned.push(ch);
        }
    }
    if cleaned.trim().is_empty() {
        return "Dictionary lookup".into();
    }
    cleaned.trim_end().to_owned()
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct LookupHistory {
    pub searches: Vec<SearchQuery>,
    pub dictionary: Vec<DictionaryLookup>,
    pub vocabulary: Vec<String>,
    pub review: super::vocabulary::Vocabulary,
    pub online: Vec<crate::online_lookup::Request>,
    /// Creation times parallel to `online`; older history files have no values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    online_times: Vec<Option<i64>>,
    pub online_languages: super::online_panel::Languages,
}

impl LookupHistory {
    pub fn load(path: &Path) -> Self {
        let mut history: Self = read_import_file(path, MAX_HISTORY_BYTES)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        history.searches.retain(|item| {
            item.text.len() <= crate::search::MAX_QUERY_BYTES
                && if item.regular_expression {
                    !item.text.is_empty()
                } else {
                    !item.text.trim().is_empty()
                }
        });
        history.dictionary.retain(DictionaryLookup::valid);
        let mut times = std::mem::take(&mut history.online_times)
            .into_iter()
            .chain(std::iter::repeat(None));
        let mut online = Vec::with_capacity(history.online.len());
        let mut online_times = Vec::with_capacity(history.online.len());
        for request in history.online.drain(..) {
            let time = times.next().flatten().filter(|time| valid_time(*time));
            if request.validate().is_ok() {
                online.push(request);
                online_times.push(time);
            }
        }
        history.online = online;
        history.online_times = online_times;
        let mut seen = std::collections::BTreeSet::new();
        history
            .vocabulary
            .retain(|word| valid(word) && seen.insert(word.clone()));
        history.online_languages.normalize();
        history.review.words.retain(|word, _| valid(word));
        for word in &history.vocabulary {
            history.review.words.entry(word.clone()).or_default();
        }
        for word in history.review.words.keys() {
            if seen.insert(word.clone()) {
                history.vocabulary.push(word.clone());
            }
        }
        history
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let contents = serde_json::to_vec(self).map_err(io::Error::other)?;
        if contents.len() as u64 > MAX_HISTORY_BYTES {
            return Err(io::Error::other(
                "Vocabulary and lookup history exceed 8 MiB",
            ));
        }
        primitive_app::save(path, &contents)
    }

    pub fn search(
        &mut self,
        text: &str,
        match_case: bool,
        ignore_accents: bool,
        regular_expression: bool,
    ) {
        let current = SearchQuery {
            // Literal spaces at either end carry word-box semantics on fixed pages.
            // Older literal queries also allowed surrounding whitespace outside the byte limit.
            text: if text.len() <= crate::search::MAX_QUERY_BYTES {
                text.to_owned()
            } else {
                text.trim().to_owned()
            },
            match_case,
            ignore_accents,
            regular_expression,
        };
        remember(&mut self.searches, current, usize::MAX);
        self.trim_query_history_to_storage_bound();
    }

    pub(super) fn lookup(&mut self, word: &str, title: &str, time: Option<i64>) {
        self.dictionary.insert(
            0,
            DictionaryLookup::Recorded {
                word: word.to_owned(),
                book_title: book_title(title),
                time: time.filter(|&time| valid_time(time)),
            },
        );
        self.trim_query_history_to_storage_bound();
    }

    fn trim_query_history_to_storage_bound(&mut self) {
        self.sync_online_times();
        let Ok(mut bytes) = serde_json::to_vec(self).map(|bytes| bytes.len()) else {
            return;
        };
        while bytes as u64 > MAX_HISTORY_BYTES {
            let cost = |len: usize, item: Option<Vec<u8>>| {
                item.map(|encoded| encoded.len() + usize::from(len > 1))
            };
            let online_cost = cost(
                self.online.len(),
                self.online
                    .last()
                    .and_then(|request| serde_json::to_vec(request).ok()),
            )
            .zip(cost(
                self.online_times.len(),
                self.online_times
                    .last()
                    .and_then(|time| serde_json::to_vec(time).ok()),
            ))
            .map(|(request, time)| request.saturating_add(time));
            let candidates = [
                cost(
                    self.searches.len(),
                    self.searches
                        .last()
                        .and_then(|query| serde_json::to_vec(query).ok()),
                ),
                cost(
                    self.dictionary.len(),
                    self.dictionary
                        .last()
                        .and_then(|lookup| serde_json::to_vec(lookup).ok()),
                ),
                online_cost,
            ];
            let Some((index, removed)) = candidates
                .into_iter()
                .enumerate()
                .filter_map(|(index, cost)| cost.map(|cost| (index, cost)))
                .max_by_key(|&(_, cost)| cost)
            else {
                break;
            };
            match index {
                0 => {
                    self.searches.pop();
                }
                1 => {
                    self.dictionary.pop();
                }
                _ => {
                    self.online.pop();
                    self.online_times.pop();
                }
            }
            bytes = bytes.saturating_sub(removed);
        }
    }

    pub fn online(&mut self, request: crate::online_lookup::Request) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|duration| i64::try_from(duration.as_secs()).ok());
        self.online_at(request, now);
    }

    fn online_at(&mut self, request: crate::online_lookup::Request, time: Option<i64>) {
        self.sync_online_times();
        let mut index = 0;
        while index < self.online.len() {
            if self.online[index] == request {
                self.online.remove(index);
                self.online_times.remove(index);
            } else {
                index += 1;
            }
        }
        self.online.insert(0, request);
        self.online_times
            .insert(0, time.filter(|time| valid_time(*time)));
        self.trim_query_history_to_storage_bound();
    }

    pub(super) fn online_time(&self, index: usize) -> Option<i64> {
        self.online_times
            .get(index)
            .copied()
            .flatten()
            .filter(|time| valid_time(*time))
    }

    pub(super) fn clear_online(&mut self) {
        self.online.clear();
        self.online_times.clear();
    }

    fn sync_online_times(&mut self) {
        self.online_times.resize(self.online.len(), None);
        self.online_times.truncate(self.online.len());
    }

    pub fn save_word(&mut self, word: &str) -> bool {
        if let Some(index) = self.vocabulary.iter().position(|saved| saved == word) {
            self.vocabulary.remove(index);
            self.review.words.remove(word);
            return false;
        }
        self.vocabulary.insert(0, word.to_owned());
        true
    }
}

pub(super) fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_QUERY_CHARS
}

fn remember<T: PartialEq>(entries: &mut Vec<T>, entry: T, limit: usize) {
    entries.retain(|prior| prior != &entry);
    entries.insert(0, entry);
    entries.truncate(limit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_history_counts_repeats_and_bounds_title_and_time() {
        let old = DictionaryLookup::Legacy("old word".into());
        let mut history = LookupHistory {
            dictionary: vec![old],
            ..Default::default()
        };
        for timestamp in 0..70 {
            history.lookup(
                "harbour",
                &format!("  海港 \n {} ", "海".repeat(512)),
                Some(timestamp),
            );
        }
        assert_eq!(history.dictionary.len(), 71);
        assert_eq!(history.dictionary.first().unwrap().time(), Some(69));
        assert_eq!(history.dictionary.last().unwrap().word(), "old word");
        assert!(history.dictionary.iter().all(DictionaryLookup::valid));
        let title = history.dictionary[0].book_title().unwrap();
        assert!(title.starts_with("海港 "));
        assert!(title.len() <= MAX_BOOK_TITLE_BYTES);
        history.lookup("example", "\n\r", Some(LAST_TIMESTAMP + 1));
        let latest = &history.dictionary[0];
        assert_eq!(latest.book_title(), Some("Dictionary lookup"));
        assert_eq!(latest.time(), None);
    }

    #[test]
    fn search_and_dictionary_history_keep_more_than_sixty_four_entries_across_reload() {
        let mut history = LookupHistory::default();
        for index in 0..80 {
            history.search(&format!("search term {index}"), false, false, false);
            history.lookup(&format!("word{index}"), "Field Notes", Some(index));
        }
        assert_eq!(history.searches.len(), 80);
        assert_eq!(history.dictionary.len(), 80);

        let path = std::env::temp_dir().join(format!(
            "reader-lookup-history-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        history.save(&path).unwrap();
        let reopened = LookupHistory::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(reopened.searches.len(), 80);
        assert_eq!(reopened.dictionary.len(), 80);
        assert_eq!(reopened.searches.first().unwrap().text, "search term 79");
        assert_eq!(reopened.dictionary.first().unwrap().word(), "word79");
    }

    #[test]
    fn online_history_keeps_more_than_eight_entries_across_reload() {
        let mut history = LookupHistory::default();
        for index in 0..80 {
            history.online(crate::online_lookup::Request {
                service: crate::online_lookup::Service::Wikipedia,
                text: format!("Article {index}"),
                from: "en".into(),
                to: "en".into(),
                full_article: true,
                with_romanization: false,
            });
        }
        assert_eq!(history.online.len(), 80);
        assert_eq!(history.online[0].text, "Article 79");

        let path = std::env::temp_dir().join(format!(
            "reader-online-history-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        history.save(&path).unwrap();
        let reopened = LookupHistory::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(reopened.online.len(), 80);
        assert_eq!(reopened.online.first().unwrap().text, "Article 79");
    }

    #[test]
    fn online_history_prunes_oldest_requests_at_the_eight_mib_storage_bound() {
        // Enough maximum-size requests to exceed the bound: with 6,000-byte texts that is
        // about 1,400, so fill them directly and let one real lookup trim the history.
        let request = |text: String| crate::online_lookup::Request {
            service: crate::online_lookup::Service::Google,
            text,
            from: "fr".into(),
            to: "en".into(),
            full_article: false,
            with_romanization: false,
        };
        let count = MAX_HISTORY_BYTES as usize / crate::online_lookup::MAX_TEXT_BYTES + 40;
        let mut history = LookupHistory::default();
        for index in (0..count).rev() {
            let prefix = format!("{index:05}");
            history.online.push(request(format!(
                "{prefix}{}",
                "x".repeat(crate::online_lookup::MAX_TEXT_BYTES - prefix.len())
            )));
        }
        assert!(serde_json::to_vec(&history).unwrap().len() > MAX_HISTORY_BYTES as usize);
        history.online(request("latest".into()));
        let bytes = serde_json::to_vec(&history).unwrap();
        assert!(bytes.len() <= MAX_HISTORY_BYTES as usize);
        assert!(history.online.len() < count + 1);
        assert_eq!(history.online[0].text, "latest");
        assert!(!history.online.last().unwrap().text.starts_with("00000"));
    }

    #[test]
    fn online_lookup_times_survive_reload_and_refresh_when_a_lookup_repeats() {
        let request = crate::online_lookup::Request {
            service: crate::online_lookup::Service::Google,
            text: "harbour".into(),
            from: "vi".into(),
            to: "en".into(),
            full_article: false,
            with_romanization: false,
        };
        let mut history = LookupHistory::default();
        history.online_at(request.clone(), Some(1_700_000_000));
        history.online_at(request, Some(1_700_000_100));
        assert_eq!(history.online.len(), 1);
        assert_eq!(history.online_time(0), Some(1_700_000_100));

        let path = std::env::temp_dir().join(format!(
            "reader-online-time-history-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        history.save(&path).unwrap();
        let reopened = LookupHistory::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(reopened.online_time(0), Some(1_700_000_100));
    }

    #[test]
    fn legacy_online_lookup_history_without_times_still_loads() {
        let history: LookupHistory = serde_json::from_value(serde_json::json!({
            "online": [{
                "service": "Wikipedia",
                "text": "Reader",
                "from": "en",
                "to": "en",
                "full_article": true,
                "with_romanization": false
            }]
        }))
        .unwrap();
        assert_eq!(history.online.len(), 1);
        assert_eq!(history.online_time(0), None);
    }

    #[test]
    fn lookup_history_prunes_oldest_queries_at_the_eight_mib_storage_bound() {
        let mut history = LookupHistory::default();
        history.searches = (0..40_000)
            .rev()
            .map(|index| SearchQuery {
                text: format!(
                    "{index:05}{}",
                    "x".repeat(crate::search::MAX_QUERY_BYTES - 5)
                ),
                match_case: false,
                ignore_accents: false,
                regular_expression: false,
            })
            .collect();
        assert!(serde_json::to_vec(&history).unwrap().len() > MAX_HISTORY_BYTES as usize);

        history.trim_query_history_to_storage_bound();

        let bytes = serde_json::to_vec(&history).unwrap();
        assert!(bytes.len() <= MAX_HISTORY_BYTES as usize);
        assert_eq!(
            history.searches.first().unwrap().text.get(..5),
            Some("39999")
        );
        assert!(history.searches.len() < 40_000);
    }
}
