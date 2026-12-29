use super::*;
use crate::app::tests::Fixture;

fn book(path: &str, title: &str, author: Option<&str>) -> LibraryBook {
    crate::library::test_library_book(path, title, author)
}

#[test]
fn file_search_follows_koreaders_scope_case_metadata_and_wildcards() {
    let harbor = book("Coast/Harbor Notes.epub", "Tide tables", Some("Mara Quay"));
    let deep = book("Coast/Old/Pier.pdf", "Pier survey", None);
    let other = book("Inland/Field.txt", "Field log", None);
    let folder = Path::new("Coast");
    let all = Options {
        current_folder: false,
        ..Options::default()
    };
    assert!(all.matches(&harbor, "harbor", folder));
    assert!(all.matches(&harbor, "tide quay", folder));
    assert!(all.matches(&other, "*", folder));
    // Names only.
    let names = Options {
        metadata: false,
        ..all
    };
    assert!(!names.matches(&harbor, "tide", folder));
    assert!(names.matches(&harbor, "notes", folder));
    // Case.
    let case = Options {
        case_sensitive: true,
        ..all
    };
    assert!(!case.matches(&harbor, "harbor", folder));
    assert!(case.matches(&harbor, "Harbor", folder));
    // Wildcards match anywhere: ? one character, * any run.
    assert!(all.matches(&harbor, "h?rbor", folder));
    assert!(all.matches(&harbor, "harb*.epub", folder));
    assert!(!all.matches(&harbor, "harb?.epub", folder));
    assert!(all.matches(&deep, "p*r.pdf", folder));
    // Scope: the current folder, with or without subfolders.
    let here = Options {
        current_folder: true,
        ..all
    };
    assert!(here.matches(&deep, "pier", folder));
    assert!(!here.matches(&other, "*", folder));
    let flat = Options {
        subfolders: false,
        ..here
    };
    assert!(flat.matches(&harbor, "*", folder));
    assert!(!flat.matches(&deep, "*", folder));
}

#[test]
fn library_search_uses_the_options_and_remembers_the_last_search() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.library_query = "*".into();
    let results = app.library_items().count();
    assert!(results >= 1, "the fixture library has a book");
    app.file_search_command(Command::Open).unwrap();
    assert_eq!(app.screen, Screen::FileSearchOptions);
    app.file_search_command(Command::CaseSensitive).unwrap();
    assert_eq!(app.file_search_checked(Command::CaseSensitive), Some(true));
    app.remember_library_query("tide");
    app.library_query.clear();
    app.file_search_command(Command::LastResults).unwrap();
    assert_eq!(app.library_query, "tide");
    assert_eq!(app.screen, Screen::Library);
}

#[test]
fn wildcard_search_handles_long_runs_without_combinatorial_backtracking() {
    let line: Vec<_> = "the old ferry and the new ferry".chars().collect();
    let pattern: Vec<_> = format!("{}z", "*".repeat(95)).chars().collect();
    assert!(!wildcard_find(&line, &pattern));
    for pattern in [
        "old**?e*new",
        "new*?y",
        "??rry***",
        "ferry*new*ferry",
        "***",
    ] {
        assert!(wildcard_find(&line, &pattern.chars().collect::<Vec<_>>()));
    }
    for pattern in ["new*old", "old*new*old", "ferry*ferry*ferry"] {
        assert!(!wildcard_find(&line, &pattern.chars().collect::<Vec<_>>()));
    }
}

#[test]
fn only_an_open_book_offers_text_search_and_it_never_filters_the_library() {
    use crate::app::top_config::TopGroup;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.show(Screen::Library);
    assert!(app.activate(Action::Show(Screen::Find)).is_err());
    assert_eq!(app.screen, Screen::Library);
    assert!(
        app.top_config_items(TopGroup::Search)
            .iter()
            .all(|item| !matches!(item.action, Action::Show(Screen::Find)))
    );
    app.open_path(&fixture.book).unwrap();
    app.library_query = "coast".into();
    let items = app.top_config_items(TopGroup::Search);
    assert!(!items.iter().any(|item| matches!(
        item.action,
        Action::FileSearch(_) | Action::Show(Screen::LibraryFind)
    )));
    let find = items
        .into_iter()
        .find(|item| matches!(item.action, Action::Show(Screen::Find)))
        .unwrap();
    assert_eq!(find.title, "Find in book");
    app.activate(find.action).unwrap();
    assert_eq!(app.screen, Screen::Book);
    assert!(app.inline_find.is_some());
    assert_ne!(app.editor.string(), app.library_query);
    assert_eq!(app.library_query, "coast");
}
