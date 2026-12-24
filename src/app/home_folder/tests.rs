use super::*;
use crate::app::tests::Fixture;
use primitive_app::App;

#[test]
fn the_home_folder_starts_browsing_shows_as_home_and_can_lock_like_koreader() {
    let fixture = Fixture::new();
    let manga = fixture.root.join("Shelf/Manga");
    fs::create_dir_all(&manga).unwrap();
    fs::write(manga.join("Cells.txt"), "Tide.").unwrap();
    let mut app = fixture.app();
    app.library.scan().unwrap();
    app.browse_to(PathBuf::from("Shelf")).unwrap();
    assert!(
        app.home_folder_items()
            .iter()
            .any(|item| item.title == "Set as home folder"
                && item.detail.as_deref() == Some("Shelf"))
    );
    app.activate(Action::HomeFolder(Command::SetCurrent))
        .unwrap();
    assert_eq!(app.home_folder.path, Path::new("Shelf"));
    app.show(crate::app::Screen::LibraryLayout);
    crate::app::tests::capture_test_screen(
        &app,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        "READER_LIBRARY_VIEW_SCREENSHOT",
        false,
    );

    // "Shorten home folder" (on by default) names the home "Home".
    assert_eq!(app.library_path_title(Path::new("Shelf")), "Home");
    assert_eq!(
        app.library_path_title(Path::new("Shelf/Manga")),
        "Home / Manga"
    );
    assert_eq!(app.library_path_title(Path::new("")), "Documents");
    // Away from home, a row goes back there.
    app.browse_to(PathBuf::from("Shelf/Manga")).unwrap();
    let first = app.library_items().next().unwrap();
    assert_eq!(first.title, "Home folder");
    assert!(matches!(first.action, Action::Browse(ref path) if path == Path::new("Shelf")));
    app.browse_to(PathBuf::from("Shelf")).unwrap();
    assert!(app.library_items().all(|item| item.title != "Home folder"));

    // Lock: Up stops at home.
    assert!(app.up_action().is_some());
    app.activate(Action::HomeFolder(Command::ToggleLock))
        .unwrap();
    assert!(app.up_action().is_none());

    // Reader starts in the home folder.
    let reopened = fixture.app();
    assert_eq!(reopened.browser.directory(), Path::new("Shelf"));
    assert!(reopened.home_folder.lock);

    app.activate(Action::HomeFolder(Command::ToggleShorten))
        .unwrap();
    assert_eq!(
        app.library_path_title(Path::new("Shelf")),
        "Documents / Shelf"
    );
    app.activate(Action::HomeFolder(Command::Reset)).unwrap();
    assert!(!app.home_folder.is_set() && !app.home_folder.lock);
    assert!(app.up_action().is_some());

    // A home folder that went away falls back to Documents.
    app.activate(Action::HomeFolder(Command::SetCurrent))
        .unwrap();
    fs::remove_dir_all(fixture.root.join("Shelf")).unwrap();
    let fallback = fixture.app();
    assert!(fallback.browser.directory().as_os_str().is_empty());
    assert!(!fallback.home_folder.is_set());
}
