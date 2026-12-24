use super::*;
use crate::app::NumberField;
use crate::app::bookmark_browser;
use crate::app::character_page_settings::PageJumpTarget;
use crate::app::selection_viewport_tests::{adopt, capture, key, tap};
use crate::app::tests::{Fixture, capture_test_screen, tap_contents_item};
use primitive_app::WIDTH;
#[cfg(feature = "multi-touch")]
use primitive_app::{MultiTouchHold, MultiTouchHoldPhase};
use primitive_ui::Key;
#[cfg(feature = "multi-touch")]
use primitive_ui::MultiTouch;
use std::{fs, path::PathBuf, time::Duration};

fn canvas_reader(fixture: &Fixture) -> Reader {
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
    app.controls.dictionary_on_single_word = Some(false);
    app
}

fn release(x: f32, y: f32) -> Input {
    Input::HoldRelease {
        start_x: x,
        start_y: y,
        x,
        y,
        held_ms: 900,
    }
}

fn long_plain_text(fixture: &Fixture) -> PathBuf {
    let path = fixture.root.join("Long reading session.txt");
    fs::write(
        &path,
        "A measured sentence for reading gesture coverage.\n".repeat(5_000),
    )
    .unwrap();
    path
}

#[test]
fn the_skim_binding_is_labelled_for_the_skim_screen_it_opens() {
    let label = Binding::ALL
        .iter()
        .find(|entry| entry.0 == Binding::Skim)
        .map(|entry| entry.1);
    assert_eq!(label, Some("Skim"));
    let page_browser_label = Binding::ALL
        .iter()
        .find(|entry| entry.0 == Binding::PageBrowser)
        .map(|entry| entry.1);
    assert_eq!(page_browser_label, Some("Page browser"));
}

#[test]
fn page_browser_binding_opens_the_pages_thumbnail_screen() {
    let fixture = Fixture::new();
    let long = fixture.root.join("Long Chapter.epub");
    fs::write(
        &long,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long).unwrap();

    assert!(
        app.dispatch_gesture_binding(Binding::PageBrowser, None)
            .is_some()
    );
    assert_eq!(app.screen, Screen::PageOverview);
    assert!(app.overview.is_some());

    let mut fixed_app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Page browser fixture.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    fixed_app.open_path(&pdf).unwrap();
    assert!(
        fixed_app
            .dispatch_gesture_binding(Binding::PageBrowser, None)
            .is_some()
    );
    assert_eq!(fixed_app.screen, Screen::PageOverview);
    assert!(fixed_app.overview.is_some());
}

#[test]
fn show_bottom_menu_dispatcher_action_opens_only_the_reading_controls_bar() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.open_reading_edge(true, WIDTH as f32 / 2.0);
    assert!(app.reading_top);

    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::ShowBottomMenu && *label == "Show bottom menu"
    }));
    assert!(
        app.dispatch_gesture_binding(Binding::ShowBottomMenu, None)
            .is_some()
    );

    assert!(!app.reading_top);
    assert!(app.reading_bottom);
    assert_eq!(app.screen, app.tools_screen());
}

#[test]
fn relative_front_light_dispatcher_actions_adjust_the_matching_live_control() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    use crate::app::quick_display::DisplayLevel;

    for (control, increase, decrease, label) in [
        (
            DisplayLevel::FrontLight,
            Binding::IncreaseFrontLight,
            Binding::DecreaseFrontLight,
            "front light brightness",
        ),
        (
            DisplayLevel::Warmth,
            Binding::IncreaseWarmth,
            Binding::DecreaseWarmth,
            "front light warmth",
        ),
    ] {
        assert!(Binding::ALL.iter().any(|(binding, action_label)| {
            *binding == increase && action_label.contains(label)
        }));
        assert!(Binding::ALL.iter().any(|(binding, action_label)| {
            *binding == decrease && action_label.contains(label)
        }));

        app.activate(Action::SetDisplayLevel(control, 5)).unwrap();
        assert!(app.dispatch_gesture_binding(increase, None).is_some());
        assert_eq!(app.quick_display.level(control), Some(6));

        assert!(app.dispatch_gesture_binding(decrease, None).is_some());
        assert_eq!(app.quick_display.level(control), Some(5));
    }
}

#[test]
fn absolute_and_custom_step_display_dispatcher_actions_use_the_shared_controls() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    use crate::app::quick_display::DisplayLevel;

    for (binding, control, expected) in [
        (
            Binding::SetFrontLightLevel(20),
            DisplayLevel::FrontLight,
            20,
        ),
        (
            Binding::AdjustFrontLightLevel(-8),
            DisplayLevel::FrontLight,
            12,
        ),
        (Binding::SetWarmthLevel(20), DisplayLevel::Warmth, 20),
        (Binding::AdjustWarmthLevel(3), DisplayLevel::Warmth, 23),
    ] {
        assert!(binding.valid_argument());
        assert!(app.dispatch_gesture_binding(binding, None).is_some());
        assert_eq!(app.quick_display.level(control), Some(expected));
    }

    assert!(!Binding::SetFrontLightLevel(25).valid_argument());
    assert!(!Binding::AdjustWarmthLevel(0).valid_argument());
    assert!(Binding::SetWarmthLevel(0).valid_argument());
    assert!(
        app.dispatch_gesture_binding(Binding::SetWarmthLevel(0), None)
            .is_some()
    );
    assert_eq!(app.quick_display.level(DisplayLevel::Warmth), Some(0));
}

#[test]
fn bookmark_search_binding_opens_saved_mark_search_for_the_current_book() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    assert_eq!(Binding::ALL.len(), 346);
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SearchBookmarks && *label == "Search bookmarks, highlights and notes"
    }));
    assert!(
        app.dispatch_gesture_binding(Binding::SearchBookmarks, None)
            .is_some()
    );
    assert_eq!(app.screen, Screen::BookmarkFind);
}

#[test]
fn save_reading_data_dispatcher_binding_commits_without_leaving_the_book() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.controls.metadata_save = crate::reading_controls::MetadataSave::CloseOrSleep;
    app.save().unwrap();
    app.follow_reflow_page(1, 0).unwrap();
    app.activate(Action::AddBookmark).unwrap();

    let book = app.open_book_id().unwrap();
    let position = app.current_position().unwrap();
    let previous = crate::library::Library::open(&fixture.root, &fixture.state).unwrap();
    assert!(previous.state(book).unwrap().bookmarks.is_empty());
    assert_eq!(Binding::ALL.len(), 346);
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SaveReadingData && *label == "Save reading data"
    }));

    let screen = app.screen;
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SaveReadingData, None),
        Some(Change::Partial)
    );
    assert_eq!(app.screen, screen);
    assert_eq!(app.current_position(), Some(position.clone()));
    assert_eq!(app.notice.as_deref(), Some("Reading data saved"));

    let saved = crate::library::Library::open(&fixture.root, &fixture.state).unwrap();
    let state = saved.state(book).unwrap();
    assert_eq!(state.position, Some(position));
    assert_eq!(state.bookmarks.len(), 1);
}

#[test]
fn folder_file_dispatcher_bindings_open_adjacent_documents() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("Reading order");
    fs::create_dir(&folder).unwrap();
    let first = folder.join("Volume 1.txt");
    let second = folder.join("Volume 2.txt");
    fs::write(&first, "First volume.").unwrap();
    fs::write(&second, "Second volume.").unwrap();

    let mut app = canvas_reader(&fixture);
    app.open_path(&first).unwrap();
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::PreviousFileInFolder && *label == "Open previous file in book folder"
    }));
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::NextFileInFolder && *label == "Open next file in book folder"
    }));

    assert!(
        app.dispatch_gesture_binding(Binding::NextFileInFolder, None)
            .is_some()
    );
    assert_eq!(
        app.current_document().unwrap().0.path,
        folder
            .strip_prefix(&fixture.root)
            .unwrap()
            .join("Volume 2.txt")
    );
    assert!(
        app.dispatch_gesture_binding(Binding::PreviousFileInFolder, None)
            .is_some()
    );
    assert_eq!(
        app.current_document().unwrap().0.path,
        folder
            .strip_prefix(&fixture.root)
            .unwrap()
            .join("Volume 1.txt")
    );
}

#[test]
fn book_dispatcher_actions_open_status_info_description_and_cover_views() {
    let fixture = Fixture::new();
    let expected = [
        (Binding::BookStatus, "Book status"),
        (Binding::BookInfo, "Book information"),
        (Binding::BookDescription, "Book description"),
        (Binding::BookCover, "Book cover"),
    ];
    assert_eq!(Binding::ALL.len(), 346);
    for (binding, label) in expected {
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, title)| { *candidate == binding && *title == label })
        );
    }

    for binding in [Binding::BookStatus, Binding::BookInfo] {
        let mut app = canvas_reader(&fixture);
        app.open_path(&fixture.book).unwrap();
        assert!(app.dispatch_gesture_binding(binding, None).is_some());
        assert_eq!(app.screen, Screen::BookDetails);
        let rows = app.items();
        assert!(rows.iter().any(|item| item.title == "Reading activity"));
        assert!(rows.iter().any(|item| item.title == "Rating and review"));
    }

    let mut description = canvas_reader(&fixture);
    description.open_path(&fixture.book).unwrap();
    assert!(
        description
            .dispatch_gesture_binding(Binding::BookDescription, None)
            .is_some()
    );
    assert!(matches!(
        description.screen,
        Screen::BookmarkBrowser(bookmark_browser::Page::Description)
    ));

    let cover_path = fixture.root.join("Book cover.png");
    image::GrayImage::from_pixel(32, 48, image::Luma([192]))
        .save(&cover_path)
        .unwrap();
    let mut cover = canvas_reader(&fixture);
    cover.open_path(&fixture.book).unwrap();
    let book_id = cover.open_book_id().unwrap();
    cover
        .library
        .set_custom_cover(book_id, Some(PathBuf::from("Book cover.png")))
        .unwrap();
    assert!(
        cover
            .dispatch_gesture_binding(Binding::BookCover, None)
            .is_some()
    );
    assert_eq!(cover.screen, Screen::Illustration);
}

#[test]
fn word_expansion_dispatcher_presets_apply_per_book_to_reflow() {
    let fixture = Fixture::new();
    assert_eq!(Binding::ALL.len(), 346);
    for (binding, label) in [
        (Binding::SetWordExpansion(0), "Set word expansion: None"),
        (Binding::SetWordExpansion(5), "Set word expansion: Some"),
        (Binding::SetWordExpansion(15), "Set word expansion: More"),
    ] {
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, title)| *candidate == binding && *title == label)
        );
    }

    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let book_id = app.open_book_id().unwrap();
    let anchor = crate::app::position(&app.active.as_ref().unwrap().reading).anchor;
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetWordExpansion(15), None),
        Some(Change::Partial | Change::Full)
    ));
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .word_expansion,
        15
    );
    assert_eq!(
        app.library
            .state(book_id)
            .unwrap()
            .preferences
            .word_expansion,
        Some(15)
    );
    assert_eq!(
        crate::app::position(&app.active.as_ref().unwrap().reading).anchor,
        anchor
    );
}

#[test]
fn font_weight_and_contrast_dispatcher_presets_apply_per_book_and_keep_the_reading_anchor() {
    let fixture = Fixture::new();
    assert_eq!(Binding::ALL.len(), 346);
    let weight = Binding::SetFontWeight(2);
    let contrast = Binding::SetFontContrast(43);
    let hinting = Binding::SetFontHinting(crate::FontHinting::Native);
    let kerning = Binding::SetFontKerning(crate::FontKerningMode::Good);
    assert!(weight.valid_argument() && weight.profile_eligible());
    assert!(contrast.valid_argument() && contrast.profile_eligible());
    assert!(!Binding::SetFontWeight(4).valid_argument());
    assert!(!Binding::SetFontContrast(11).valid_argument());
    for binding in [weight, contrast, hinting, kerning] {
        let encoded = serde_json::to_vec(&binding).unwrap();
        assert_eq!(
            serde_json::from_slice::<Binding>(&encoded).unwrap(),
            binding
        );
        assert!(Binding::ALL.iter().any(|(choice, _)| *choice == binding));
    }

    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let book_id = app.open_book_id().unwrap();
    let anchor = crate::app::position(&app.active.as_ref().unwrap().reading).anchor;

    assert!(matches!(
        app.dispatch_gesture_binding(weight, None),
        Some(Change::Partial | Change::Full)
    ));
    let state = app.library.state(book_id).unwrap();
    assert_eq!(state.preferences.font_weight_delta, Some(1.0));
    assert_eq!(state.preferences.bold_text, false);
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .font_weight_delta,
        1.0
    );

    assert!(matches!(
        app.dispatch_gesture_binding(contrast, None),
        Some(Change::Partial | Change::Full)
    ));
    let state = app.library.state(book_id).unwrap();
    assert_eq!(state.preferences.font_gamma_index, Some(43));
    assert_eq!(state.preferences.text_contrast, false);
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .font_gamma_index,
        43
    );
    assert!(matches!(
        app.dispatch_gesture_binding(hinting, None),
        Some(Change::Partial | Change::Full)
    ));
    assert_eq!(
        app.library.state(book_id).unwrap().preferences.font_hinting,
        crate::FontHinting::Native
    );
    assert!(matches!(
        app.dispatch_gesture_binding(kerning, None),
        Some(Change::Partial | Change::Full)
    ));
    let state = app.library.state(book_id).unwrap();
    assert_eq!(
        state.preferences.font_kerning_mode,
        Some(crate::FontKerningMode::Good)
    );
    assert_eq!(state.preferences.font_kerning, Some(true));
    assert_eq!(
        crate::app::position(&app.active.as_ref().unwrap().reading).anchor,
        anchor
    );
}

#[test]
fn reflow_renderer_dispatcher_choices_apply_and_save_per_book() {
    let fixture = Fixture::new();
    let choices = [
        (Binding::SetPublisherStyles(false), "Set publisher CSS: Off"),
        (Binding::SetPublisherStyles(true), "Set publisher CSS: On"),
        (Binding::SetEmbeddedFonts(false), "Set embedded fonts: Off"),
        (Binding::SetEmbeddedFonts(true), "Set embedded fonts: On"),
        (Binding::SetRenderDpi(167), "Set content DPI: 167"),
        (Binding::SetSmoothImages(false), "Set image scaling: Fast"),
        (Binding::SetSmoothImages(true), "Set image scaling: Best"),
        (
            Binding::SetNightImagesInverted(false),
            "Set night images: Original",
        ),
        (
            Binding::SetNightImagesInverted(true),
            "Set night images: Inverted",
        ),
        (Binding::SetPageScroll(false), "Set page mode: Paged"),
        (Binding::SetPageScroll(true), "Set page mode: Continuous"),
        (
            Binding::SetTopStatusHeader(false),
            "Set top status header: Off",
        ),
        (
            Binding::SetTopStatusHeader(true),
            "Set top status header: On",
        ),
        (
            Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Legacy),
            "Set render mode: Legacy",
        ),
        (
            Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Flat),
            "Set render mode: Flat",
        ),
        (
            Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Book),
            "Set render mode: Book",
        ),
        (
            Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Web),
            "Set render mode: Web",
        ),
    ];
    assert_eq!(Binding::ALL.len(), 346);

    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let book_id = app.open_book_id().unwrap();
    let anchor = crate::app::position(&app.active.as_ref().unwrap().reading).anchor;
    assert!(!Binding::SetRenderDpi(123).valid_argument());
    for (binding, label) in choices {
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, title)| *candidate == binding && *title == label)
        );
        assert!(binding.profile_eligible());
        let encoded = serde_json::to_vec(&binding).unwrap();
        assert_eq!(
            serde_json::from_slice::<Binding>(&encoded).unwrap(),
            binding
        );
    }

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetPublisherStyles(false), None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(
        !app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .publisher_styles
    );
    assert_eq!(
        app.library
            .state(book_id)
            .unwrap()
            .preferences
            .publisher_styles,
        Some(false)
    );
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetEmbeddedFonts(false), None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(
        !app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .embedded_fonts
    );
    assert_eq!(
        app.library
            .state(book_id)
            .unwrap()
            .preferences
            .embedded_fonts,
        Some(false)
    );
    for binding in [
        Binding::SetRenderDpi(167),
        Binding::SetSmoothImages(true),
        Binding::SetNightImagesInverted(false),
    ] {
        assert!(matches!(
            app.dispatch_gesture_binding(binding, None),
            Some(Change::Partial | Change::Full)
        ));
    }
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert_eq!(settings.render_dpi, 167);
    assert!(settings.smooth_images);
    assert!(!settings.invert_night_images);
    let preferences = app.library.state(book_id).unwrap().preferences.clone();
    assert_eq!(preferences.render_dpi, Some(167));
    assert_eq!(preferences.smooth_images, Some(true));
    assert!(!preferences.invert_night_images);
    for binding in [
        Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Web),
        Binding::SetPageScroll(true),
        Binding::SetPageScroll(false),
        Binding::SetTopStatusHeader(true),
    ] {
        assert!(matches!(
            app.dispatch_gesture_binding(binding, None),
            Some(Change::Partial | Change::Full)
        ));
    }
    assert_eq!(
        app.library
            .state(book_id)
            .unwrap()
            .preferences
            .publisher_render_mode,
        Some(crate::PublisherRenderMode::Web)
    );
    assert!(!app.active.as_ref().unwrap().reading.config.scroll);
    assert_eq!(
        app.library.state(book_id).unwrap().top_status_header,
        Some(true)
    );
    assert_eq!(
        crate::app::position(&app.active.as_ref().unwrap().reading).anchor,
        anchor
    );
}

#[test]
fn relative_page_jump_gesture_accepts_and_persists_arbitrary_signed_counts() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let gesture = Gesture::TapTopRight;
    let choices = app.gestures.choices(
        gesture,
        &app.book_shortcuts,
        &app.footer_presets,
        &app.available_fonts,
        app.selected_reading_font(),
        &app.dictionary_settings.presets,
    );
    assert!(choices.iter().any(|item| {
        item.title == "Turn pages by…"
            && matches!(
                item.action,
                Action::Show(Screen::NumberingValue(NumberField::GesturePageJump(
                    PageJumpTarget::Gesture(target),
                ))) if target == gesture
            )
    }));

    let field = NumberField::GesturePageJump(PageJumpTarget::Gesture(gesture));
    app.show(Screen::NumberingValue(field));
    app.editor.text = "-23".chars().collect();
    app.apply_numbering_input(field).unwrap();
    assert_eq!(app.screen, Screen::Gestures);
    assert_eq!(app.gestures.relative_page_jump(gesture), Some(-23));

    let reopened = canvas_reader(&fixture);
    assert_eq!(reopened.gestures.relative_page_jump(gesture), Some(-23));
    assert_eq!(
        Binding::TurnPages(-23).label(&reopened.book_shortcuts),
        "Turn pages by -23"
    );

    let mut bounded = canvas_reader(&fixture);
    bounded.show(Screen::NumberingValue(field));
    bounded.editor.text = "101".chars().collect();
    assert!(bounded.apply_numbering_input(field).is_err());
    bounded.editor.text = "0".chars().collect();
    assert!(bounded.apply_numbering_input(field).is_err());
}

#[test]
fn gesture_sequences_preserve_the_single_binding_and_persist_ordered_actions() {
    let fixture = Fixture::new();
    let gesture = Gesture::TapTopRight;
    let mut app = canvas_reader(&fixture);
    app.gestures.set(gesture, Binding::Contents).unwrap();
    app.gestures
        .add_sequence_action(gesture, Binding::Next)
        .unwrap();
    app.gestures
        .add_sequence_action(gesture, Binding::Bookmarks)
        .unwrap();

    assert_eq!(
        (0..3)
            .map(|index| app.gestures.sequence_action(gesture, index).unwrap())
            .collect::<Vec<_>>(),
        [Binding::Contents, Binding::Next, Binding::Bookmarks]
    );
    assert_eq!(app.gestures.get(gesture), Binding::Contents);
    let sequence_screen = Screen::GestureSequence(gesture);
    app.show(sequence_screen);
    assert!(app.items().iter().any(|item| {
        item.title == "2. Next page"
            && matches!(item.action, Action::Show(Screen::GestureSequenceAction(target, 1)) if target == gesture)
    }));

    let reopened = canvas_reader(&fixture);
    assert_eq!(
        (0..3)
            .map(|index| reopened.gestures.sequence_action(gesture, index).unwrap())
            .collect::<Vec<_>>(),
        [Binding::Contents, Binding::Next, Binding::Bookmarks]
    );
    assert_eq!(reopened.gestures.get(gesture), Binding::Contents);

    let mut reordered = canvas_reader(&fixture);
    reordered
        .gestures
        .move_sequence_action(gesture, 2, -1)
        .unwrap();
    assert_eq!(
        (0..3)
            .map(|index| reordered.gestures.sequence_action(gesture, index).unwrap())
            .collect::<Vec<_>>(),
        [Binding::Contents, Binding::Bookmarks, Binding::Next]
    );
    reordered.gestures.set(gesture, Binding::Ignore).unwrap();
    assert_eq!(reordered.gestures.sequence(gesture), None);
    assert_eq!(reordered.gestures.get(gesture), Binding::Ignore);
}

#[test]
fn gesture_sequences_support_configurable_signed_page_jumps() {
    let fixture = Fixture::new();
    let gesture = Gesture::TapBottomRight;
    let mut app = canvas_reader(&fixture);
    let choices = app.gestures.sequence_choices(
        gesture,
        None,
        &app.book_shortcuts,
        &app.footer_presets,
        &app.available_fonts,
        app.selected_reading_font(),
        &app.dictionary_settings.presets,
    );
    assert!(choices.iter().any(|item| {
        item.title == "Turn pages by…"
            && matches!(item.action, Action::AddGestureSequenceJump(target) if target == gesture)
    }));

    let target = PageJumpTarget::GestureSequence(gesture, 0);
    let field = NumberField::GesturePageJump(target);
    app.activate(Action::AddGestureSequenceJump(gesture))
        .unwrap();
    assert_eq!(app.screen, Screen::NumberingValue(field));
    app.editor.text = "-37".chars().collect();
    app.apply_numbering_input(field).unwrap();
    assert_eq!(app.screen, Screen::GestureSequence(gesture));
    assert_eq!(
        app.gestures.sequence_action(gesture, 0),
        Some(Binding::TurnPages(-37))
    );

    let reopened = canvas_reader(&fixture);
    assert_eq!(
        reopened.gestures.sequence_action(gesture, 0),
        Some(Binding::TurnPages(-37))
    );
}

#[test]
fn gesture_sequences_persist_cycle_and_quick_menu_customization() {
    use super::multiswipes::{QuickMenuPosition, RunMode};

    let fixture = Fixture::new();
    let gesture = Gesture::TapTopRight;
    let mut app = canvas_reader(&fixture);
    app.gestures
        .add_sequence_action(gesture, Binding::Next)
        .unwrap();
    app.gestures
        .add_sequence_action(gesture, Binding::Bookmarks)
        .unwrap();

    app.gestures
        .set_sequence_mode(gesture, RunMode::OneByOne)
        .unwrap();
    let mut reopened = canvas_reader(&fixture);
    assert_eq!(reopened.gestures.sequence_mode(gesture), RunMode::OneByOne);
    assert_eq!(
        reopened.gestures.next_sequence_action(gesture),
        Some(Binding::Next)
    );
    assert_eq!(
        reopened.gestures.next_sequence_action(gesture),
        Some(Binding::Bookmarks)
    );
    assert_eq!(
        reopened.gestures.next_sequence_action(gesture),
        Some(Binding::Next)
    );

    reopened
        .gestures
        .set_sequence_mode(gesture, RunMode::QuickMenu)
        .unwrap();
    reopened
        .gestures
        .set_sequence_quick_menu_position(gesture, QuickMenuPosition::BottomRight)
        .unwrap();
    reopened
        .gestures
        .toggle_sequence_quick_menu_keep_open(gesture)
        .unwrap();
    reopened
        .gestures
        .rename_sequence_action(gesture, 0, "Open contents")
        .unwrap();
    reopened
        .gestures
        .toggle_sequence_separator(gesture, 0)
        .unwrap();

    let persisted = canvas_reader(&fixture);
    assert_eq!(
        persisted.gestures.sequence_mode(gesture),
        RunMode::QuickMenu
    );
    assert_eq!(
        persisted.gestures.sequence_quick_menu_position(gesture),
        QuickMenuPosition::BottomRight
    );
    assert!(persisted.gestures.sequence_quick_menu_keep_open(gesture));
    assert_eq!(
        persisted.gestures.sequence_action_name(gesture, 0),
        Some("Open contents")
    );
    assert!(persisted.gestures.sequence_separator(gesture, 0));

    let mut reader = canvas_reader(&fixture);
    reader
        .gestures
        .set_sequence_action(gesture, 1, Binding::Next)
        .unwrap();
    reader
        .gestures
        .set_sequence_mode(gesture, RunMode::OneByOne)
        .unwrap();
    reader.open_path(&long_plain_text(&fixture)).unwrap();
    let initial_page = reader.active.as_ref().unwrap().reading.page;
    // Next page queues a turn; finish it on the next tick, as the reading loop does.
    let mut turn = |reader: &mut Reader| {
        let change = reader.dispatch_gesture_sequence(gesture, None);
        assert!(change.is_some(), "the sequence ran no action");
        if let Some(due) = reader.deadline() {
            reader.tick(due + Duration::from_secs(1));
        }
    };
    turn(&mut reader);
    assert_eq!(
        reader.active.as_ref().unwrap().reading.page,
        initial_page + 1
    );
    turn(&mut reader);
    assert_eq!(
        reader.active.as_ref().unwrap().reading.page,
        initial_page + 2
    );

    reader
        .gestures
        .set_sequence_mode(gesture, RunMode::QuickMenu)
        .unwrap();
    assert_eq!(
        reader.dispatch_gesture_sequence(gesture, Some((700.0, 100.0))),
        Some(Change::Partial)
    );
    assert!(reader.multiswipe_menu.is_some());
    assert_eq!(
        reader.multiswipe_menu_input(Input::PageBack),
        Some(Change::Partial)
    );
    assert!(reader.multiswipe_menu.is_none());
}

#[test]
fn gesture_sequences_load_legacy_binding_only_actions() {
    use std::fs;

    let fixture = Fixture::new();
    let gesture = Gesture::TapBottomRight;
    let mut bindings = serde_json::Map::new();
    let gesture_key = serde_json::to_value(gesture)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    bindings.insert(
        gesture_key,
        serde_json::json!({
            "actions": [Binding::Next, Binding::Bookmarks],
            "mode": "execute_all",
            "quick_menu_position": "center",
            "quick_menu_keep_open": false
        }),
    );
    fs::write(
        fixture.root.join("reading-gesture-sequences.json"),
        serde_json::to_vec(&bindings).unwrap(),
    )
    .unwrap();

    let app = canvas_reader(&fixture);
    assert_eq!(
        app.gestures.sequence_action(gesture, 0),
        Some(Binding::Next)
    );
    assert_eq!(
        app.gestures.sequence_action(gesture, 1),
        Some(Binding::Bookmarks)
    );
}

#[test]
fn relative_page_jumps_are_available_in_multiswipe_bindings_and_action_chains() {
    use super::multiswipes::{Command, Shape};

    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.activate(Action::Multiswipe(Command::Toggle)).unwrap();
    let shape = Shape::try_from("west east".to_owned()).unwrap();

    app.show(Screen::MultiswipeBinding(shape));
    let binding_target = PageJumpTarget::MultiswipeBinding(shape);
    assert!(app.items().iter().any(|item| {
        item.title == "Turn pages by…"
            && matches!(
                item.action,
                Action::Show(Screen::NumberingValue(NumberField::GesturePageJump(target)))
                    if target == binding_target
            )
    }));
    let field = NumberField::GesturePageJump(binding_target);
    app.show(Screen::NumberingValue(field));
    app.editor.text = "-17".chars().collect();
    app.apply_numbering_input(field).unwrap();
    assert_eq!(
        app.gestures.multiswipes.configured_binding(shape),
        Some(Binding::TurnPages(-17))
    );

    app.show(Screen::AddMultiswipeAction(shape));
    let add_target = PageJumpTarget::MultiswipeAddAction(shape);
    let add_field = NumberField::GesturePageJump(add_target);
    assert!(app.items().iter().any(|item| {
        item.title == "Turn pages by…"
            && matches!(
                item.action,
                Action::Show(Screen::NumberingValue(field)) if field == add_field
            )
    }));
    app.show(Screen::NumberingValue(add_field));
    app.editor.text = "24".chars().collect();
    app.apply_numbering_input(add_field).unwrap();
    assert_eq!(app.screen, Screen::MultiswipeActions(shape));
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 1),
        Some(Binding::TurnPages(24))
    );

    let edit_target = PageJumpTarget::MultiswipeAction(shape, 1);
    let edit_field = NumberField::GesturePageJump(edit_target);
    app.show(Screen::NumberingValue(edit_field));
    app.editor.text = "31".chars().collect();
    app.apply_numbering_input(edit_field).unwrap();
    assert_eq!(app.screen, Screen::EditMultiswipeAction(shape, 1));
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 1),
        Some(Binding::TurnPages(31))
    );

    let reopened = canvas_reader(&fixture);
    assert_eq!(
        reopened.gestures.multiswipes.configured_binding(shape),
        Some(Binding::TurnPages(-17))
    );
    assert_eq!(
        reopened.gestures.multiswipes.action_binding(shape, 1),
        Some(Binding::TurnPages(31))
    );
}

#[test]
fn dispatcher_bindings_open_reading_tools_and_cycle_the_status_bar() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    assert_eq!(Binding::ALL.len(), 346);
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::CycleStatusBar && *label == "Toggle status bar"
    }));
    for binding in [
        Binding::PageBrowser,
        Binding::BookMapOverview,
        Binding::TogglePageFlipping,
        Binding::ToggleBookmarkFlipping,
        Binding::NearestInternalLink,
        Binding::PreviousPageLink,
        Binding::NextPageLink,
        Binding::FollowPageLink,
        Binding::ToggleReadingOrder,
        Binding::SetReadingOrder(true),
        Binding::SetReadingOrder(false),
        Binding::ToggleAlternativeContents,
        Binding::ToggleHiddenFlows,
        Binding::ToggleLinks,
        Binding::TogglePanelZoom,
        Binding::RegionalZoom,
        Binding::ChangeZoomFactor,
        Binding::CycleStatusBar,
        Binding::ToggleChapterProgressBar,
        Binding::TogglePublisherFooter,
        Binding::TogglePublisherMargins,
        Binding::CyclePageOverlapStyle,
        Binding::SaveReadingData,
        Binding::ExportAnnotations,
        Binding::HighlightStyles,
        Binding::CycleHighlightStyle,
        Binding::CycleHighlightAction,
        Binding::ReadingFont,
        Binding::DeviceFonts,
        Binding::Typography,
        Binding::ToggleCustomHyphenation,
        Binding::StyleTweaks,
        Binding::ToggleStyleTweaks,
        Binding::ReflowScan,
        Binding::FooterPresets,
        Binding::Vocabulary,
        Binding::Wikipedia,
        Binding::Translate,
        Binding::AutoTurnSettings,
        Binding::ShowReadAlarm,
        Binding::ShowReadTimer,
        Binding::StartReadTimer,
        Binding::StartReadTimerIfIdle,
        Binding::StopReadTimer,
        Binding::AddLocationToHistory,
        Binding::ClearLocationHistory,
        Binding::FirstBookmark,
        Binding::LastBookmark,
    ] {
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, _)| *candidate == binding)
        );
    }

    assert!(
        app.dispatch_gesture_binding(Binding::ReadingFont, None)
            .is_some()
    );
    assert_eq!(app.screen, Screen::ReadingFonts);
    assert!(app.font_chooser_return.is_some());
    app.close_font_chooser();
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ChangeZoomFactor, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("This action isn't available in the current reading view")
    );
    assert_eq!(app.screen, Screen::Book);

    app.dispatch_gesture_binding(Binding::BookMapOverview, None)
        .unwrap();
    assert_eq!(app.screen, Screen::BookMap);
    assert!(app.book_map_overview);
    app.activate(Action::Show(Screen::BookMap)).unwrap();
    assert!(!app.book_map_overview);

    app.dispatch_gesture_binding(Binding::ToggleAlternativeContents, None)
        .unwrap();
    assert_eq!(app.alternative_contents.confirm, Some(true));
    app.alternative_contents.confirm = None;
    let book = app.open_book_id().unwrap();
    app.dispatch_gesture_binding(Binding::ToggleHiddenFlows, None)
        .unwrap();
    assert!(app.library.state(book).unwrap().hidden_flows.enabled);
    app.dispatch_gesture_binding(Binding::ToggleHiddenFlows, None)
        .unwrap();
    assert!(!app.library.state(book).unwrap().hidden_flows.enabled);

    app.dispatch_gesture_binding(Binding::ToggleLinks, None)
        .unwrap();
    assert_eq!(app.controls.tap_links, Some(false));
    app.dispatch_gesture_binding(Binding::ToggleLinks, None)
        .unwrap();
    assert_eq!(app.controls.tap_links, Some(true));

    app.dispatch_gesture_binding(Binding::CycleStatusBar, None)
        .unwrap();
    assert_eq!(
        app.controls.status_bar,
        crate::reading_controls::StatusBar::Remaining
    );
    app.controls.footer_all_at_once = true;
    app.dispatch_gesture_binding(Binding::CycleStatusBar, None)
        .unwrap();
    assert_eq!(
        app.controls.status_bar,
        crate::reading_controls::StatusBar::Minimal
    );
    app.dispatch_gesture_binding(Binding::CycleStatusBar, None)
        .unwrap();
    assert_eq!(
        app.controls.status_bar,
        crate::reading_controls::StatusBar::PageNumbers
    );
    let overlap_before = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .page_overlap_style;
    let overlap_styles = crate::PageOverlapStyle::ALL;
    let overlap_index = overlap_styles
        .iter()
        .position(|style| *style == overlap_before)
        .unwrap();
    app.dispatch_gesture_binding(Binding::CyclePageOverlapStyle, None)
        .unwrap();
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .page_overlap_style,
        overlap_styles[(overlap_index + 1) % overlap_styles.len()]
    );
    let selection_actions = crate::reading_controls::SelectionLongPressAction::ALL;
    let current_selection_action = app.controls.selection_long_press_action;
    let selection_index = selection_actions
        .iter()
        .position(|action| *action == current_selection_action)
        .unwrap();
    app.dispatch_gesture_binding(Binding::CycleHighlightAction, None)
        .unwrap();
    assert_eq!(
        app.controls.selection_long_press_action,
        selection_actions[(selection_index + 1) % selection_actions.len()]
    );
    let selected_action = crate::reading_controls::SelectionLongPressAction::Wikipedia;
    app.dispatch_gesture_binding(Binding::SetHighlightAction(selected_action), None)
        .unwrap();
    assert_eq!(app.controls.selection_long_press_action, selected_action);
    let hyphenation_before = app.user_hyphenation.enabled;
    app.dispatch_gesture_binding(Binding::ToggleCustomHyphenation, None)
        .unwrap();
    assert_eq!(app.user_hyphenation.enabled, !hyphenation_before);

    let book_id = app.active.as_ref().unwrap().id;
    let original_master = app.style_store.data.book(book_id).enabled;
    app.dispatch_gesture_binding(Binding::ToggleStyleTweaks, None)
        .unwrap();
    assert_eq!(app.style_store.data.book(book_id).enabled, !original_master);
    app.dispatch_gesture_binding(Binding::ToggleStyleTweaks, None)
        .unwrap();
    assert_eq!(app.style_store.data.book(book_id).enabled, original_master);

    let preset = crate::user_styles::preset("paragraph_whitespace").unwrap();
    let binding = Binding::ToggleBookTweak(TweakId::new(&preset));
    let original_preset = app.style_store.data.enabled(book_id, preset.id);
    app.dispatch_gesture_binding(binding, None).unwrap();
    assert_eq!(
        app.style_store.data.enabled(book_id, preset.id),
        !original_preset
    );
    app.dispatch_gesture_binding(binding, None).unwrap();
    assert_eq!(
        app.style_store.data.enabled(book_id, preset.id),
        original_preset
    );

    for (binding, screen) in [
        (Binding::ExportAnnotations, Screen::ExportAnnotations),
        (Binding::Typography, Screen::Typography),
        (Binding::StyleTweaks, Screen::StyleTweaks),
        (Binding::FooterPresets, Screen::FooterPresets),
        (Binding::Vocabulary, Screen::Vocabulary),
        (Binding::AutoTurnSettings, Screen::AutoTurn),
    ] {
        app.dispatch_gesture_binding(binding, None).unwrap();
        assert_eq!(app.screen, screen);
    }

    app.dispatch_gesture_binding(Binding::CycleHighlightStyle, None)
        .unwrap();
    assert_eq!(
        app.effective_highlight_style(),
        crate::highlight_style::HighlightStyle::Underline
    );
    app.dispatch_gesture_binding(Binding::HighlightStyles, None)
        .unwrap();
    assert!(app.saved_popup.is_some());

    app.dispatch_gesture_binding(Binding::Wikipedia, None)
        .unwrap();
    assert_eq!(app.screen, Screen::OnlineEdit);
    app.dispatch_gesture_binding(Binding::Translate, None)
        .unwrap();
    assert_eq!(app.screen, Screen::OnlineLookup);
}

#[test]
fn hanging_punctuation_gesture_toggles_per_book_and_preserves_location() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let position = app.current_position().unwrap();
    let before = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .probe
        .settings
        .hanging_punctuation;
    assert!(
        Binding::ALL
            .iter()
            .any(|(binding, _)| *binding == Binding::ToggleHangingPunctuation)
    );

    assert!(
        app.dispatch_gesture_binding(Binding::ToggleHangingPunctuation, None)
            .is_some()
    );
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position(), Some(position.clone()));
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .probe
            .settings
            .hanging_punctuation,
        !before
    );

    let mut fixed = canvas_reader(&fixture);
    let path = fixture.root.join("Hanging punctuation.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    fixed.open_path(&path).unwrap();
    assert_eq!(
        fixed.dispatch_gesture_binding(Binding::ToggleHangingPunctuation, None),
        Some(Change::Partial)
    );
    assert_eq!(
        fixed.notice.as_deref(),
        Some("This action isn't available in the current reading view")
    );
}

#[test]
fn custom_contents_gesture_matches_handmade_toc_toggle_and_preserves_reading_position() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let position = app.current_position().unwrap();
    assert!(!app.custom_contents_enabled());
    assert!(
        Binding::ALL
            .iter()
            .any(|(binding, _)| *binding == Binding::ToggleCustomContents)
    );

    assert_ne!(
        app.dispatch_gesture_binding(Binding::ToggleCustomContents, None),
        Some(Change::None)
    );
    assert!(app.custom_contents_enabled());
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position(), Some(position.clone()));

    app.dispatch_gesture_binding(Binding::ToggleCustomContents, None)
        .unwrap();
    assert!(!app.custom_contents_enabled());
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_position(), Some(position));
    app.dispatch_gesture_binding(Binding::ToggleCustomContents, None)
        .unwrap();
    app.save().unwrap();

    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    assert!(reopened.custom_contents_enabled());
    assert_eq!(reopened.current_position(), app.current_position());
}

#[test]
fn reading_order_dispatcher_actions_set_toggle_and_persist_touch_direction() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    assert!(!app.touch_turn_inverted(false));
    app.dispatch_gesture_binding(Binding::SetReadingOrder(true), None)
        .unwrap();
    assert!(app.touch_turn_inverted(false));

    app.dispatch_gesture_binding(Binding::ToggleReadingOrder, None)
        .unwrap();
    assert!(!app.touch_turn_inverted(false));

    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    assert!(!reopened.touch_turn_inverted(false));
}

#[test]
fn set_visible_pages_dispatcher_switches_reflow_columns_and_persists_the_anchor() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Visible pages.epub");
    fs::write(
        &book,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    app.follow_reflow_page(0, 2).unwrap();
    let before = app.active.as_ref().unwrap().reading.anchor();

    assert_eq!(Binding::ALL.len(), 346);
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SetVisiblePages(1) && *label == "Set one page"
    }));
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SetVisiblePages(2) && *label == "Set two columns"
    }));
    assert!(!Binding::SetVisiblePages(0).valid_argument());
    assert!(!Binding::SetVisiblePages(3).valid_argument());

    app.dispatch_gesture_binding(Binding::SetVisiblePages(2), None)
        .unwrap();
    let reading = &app.active.as_ref().unwrap().reading;
    assert!(reading.config.facing_pages);
    assert!(reading.probe.settings.width < WIDTH);
    assert_eq!(reading.anchor(), before);
    app.save().unwrap();

    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&book).unwrap();
    let reading = &reopened.active.as_ref().unwrap().reading;
    assert!(reading.config.facing_pages);
    assert_eq!(reading.anchor(), before);

    reopened
        .dispatch_gesture_binding(Binding::SetVisiblePages(1), None)
        .unwrap();
    let reading = &reopened.active.as_ref().unwrap().reading;
    assert!(!reading.config.facing_pages);
    assert_eq!(reading.probe.settings.width, WIDTH);
    assert_eq!(reading.anchor(), before);
}

#[test]
fn edit_book_tweak_dispatcher_opens_the_current_book_css_editor() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Book tweak.epub");
    fs::write(
        &book,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    let before = app.current_position();

    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::EditBookTweak && *label == "Edit book-specific style tweak"
    }));
    app.dispatch_gesture_binding(Binding::EditBookTweak, None)
        .unwrap();
    assert_eq!(app.screen, Screen::StyleEditor);
    assert_eq!(app.current_position(), before);
}

#[test]
fn ko_reader_margin_dispatcher_presets_use_device_scaling_and_preserve_linked_state() {
    use crate::app::character_page_settings::{
        MarginEdge, margin_control_limit, scaled_margin_pixels,
    };

    let fixture = Fixture::new();
    let book = fixture.root.join("Margin actions.epub");
    fs::write(
        &book,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    let initial = app.active.as_ref().unwrap().reading.config.settings;
    app.follow_reflow_page(0, 2).unwrap();
    let anchor = app.active.as_ref().unwrap().reading.anchor();

    assert_eq!(Binding::ALL.len(), 346);
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SetHorizontalMargins(4) && *label == "Set L/R margins: 30"
    }));
    assert!(Binding::ALL.iter().any(|(binding, label)| {
        *binding == Binding::SetVerticalMarginsLinked(true)
            && *label == "Set top/bottom margin sync: On"
    }));
    assert!(!Binding::SetHorizontalMargins(9).valid_argument());
    assert!(!Binding::SetTopMargin(9).valid_argument());
    assert!(!Binding::SetBottomMargin(9).valid_argument());

    app.dispatch_gesture_binding(Binding::SetHorizontalMargins(4), None)
        .unwrap();
    let horizontal =
        scaled_margin_pixels(30, initial).min(margin_control_limit(initial, MarginEdge::Left));
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert_eq!(settings.left_margin(), horizontal);
    assert_eq!(settings.right_margin(), horizontal);

    app.dispatch_gesture_binding(Binding::SetTopMargin(3), None)
        .unwrap();
    let top = scaled_margin_pixels(20, initial).min(margin_control_limit(initial, MarginEdge::Top));
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert_eq!(settings.margin_top, Some(top));

    app.dispatch_gesture_binding(Binding::SetBottomMargin(5), None)
        .unwrap();
    let bottom =
        scaled_margin_pixels(50, initial).min(margin_control_limit(initial, MarginEdge::Bottom));
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert_eq!(settings.margin_bottom, Some(bottom));

    let middle = (settings.top_margin() + settings.bottom_margin()).div_ceil(2);
    app.dispatch_gesture_binding(Binding::SetVerticalMarginsLinked(true), None)
        .unwrap();
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert!(settings.link_vertical_margins);
    assert_eq!(settings.margin_top, Some(middle));
    assert_eq!(settings.margin_bottom, Some(middle));

    app.dispatch_gesture_binding(Binding::SetTopMargin(2), None)
        .unwrap();
    let linked_top =
        scaled_margin_pixels(15, initial).min(margin_control_limit(initial, MarginEdge::Top));
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    assert_eq!(settings.margin_top, Some(linked_top));
    assert_eq!(settings.margin_bottom, Some(linked_top));
    assert_eq!(app.active.as_ref().unwrap().reading.anchor(), anchor);

    app.dispatch_gesture_binding(Binding::SetVerticalMarginsLinked(false), None)
        .unwrap();
    app.save().unwrap();
    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&book).unwrap();
    let settings = reopened.active.as_ref().unwrap().reading.config.settings;
    assert!(!settings.link_vertical_margins);
    assert_eq!(settings.margin_left, Some(horizontal));
    assert_eq!(settings.margin_right, Some(horizontal));
    assert_eq!(settings.margin_top, Some(linked_top));
    assert_eq!(settings.margin_bottom, Some(linked_top));
    assert_eq!(reopened.active.as_ref().unwrap().reading.anchor(), anchor);
}

#[test]
fn chapter_progress_binding_toggles_book_and_chapter_scope_and_persists() {
    use crate::reading_controls::ProgressScope;

    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    assert_eq!(app.controls.footer_scope, ProgressScope::Book);
    app.dispatch_gesture_binding(Binding::ToggleChapterProgressBar, None)
        .unwrap();
    assert_eq!(app.controls.footer_scope, ProgressScope::Chapter);
    app.dispatch_gesture_binding(Binding::ToggleChapterProgressBar, None)
        .unwrap();
    assert_eq!(app.controls.footer_scope, ProgressScope::Book);

    app.activate(Action::SetReadingControls(ReadingControls {
        footer_scope: ProgressScope::Off,
        ..app.controls
    }))
    .unwrap();
    app.dispatch_gesture_binding(Binding::ToggleChapterProgressBar, None)
        .unwrap();
    assert_eq!(app.controls.footer_scope, ProgressScope::Book);

    let reopened = canvas_reader(&fixture);
    assert_eq!(reopened.controls.footer_scope, ProgressScope::Book);
}

#[test]
fn refresh_dispatcher_bindings_set_and_toggle_all_reader_refresh_options() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    let expected = [
        (
            Binding::SetRefreshOnChapterBoundaries(true),
            "Enable chapter-boundary refresh",
        ),
        (
            Binding::SetRefreshOnChapterBoundaries(false),
            "Disable chapter-boundary refresh",
        ),
        (
            Binding::ToggleRefreshOnChapterBoundaries,
            "Toggle chapter-boundary refresh",
        ),
        (
            Binding::SetNoRefreshOnSecondChapterPage(true),
            "Skip refresh on chapter second pages",
        ),
        (
            Binding::SetNoRefreshOnSecondChapterPage(false),
            "Refresh on chapter second pages",
        ),
        (
            Binding::ToggleNoRefreshOnSecondChapterPage,
            "Toggle second-page chapter refresh",
        ),
        (
            Binding::SetRefreshOnPagesWithImages(true),
            "Refresh pages with images",
        ),
        (
            Binding::SetRefreshOnPagesWithImages(false),
            "Skip refresh on pages with images",
        ),
        (
            Binding::ToggleRefreshOnPagesWithImages,
            "Toggle refresh on pages with images",
        ),
    ];
    for (binding, label) in expected {
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, title)| { *candidate == binding && *title == label })
        );
    }

    app.dispatch_gesture_binding(Binding::SetRefreshOnChapterBoundaries(true), None)
        .unwrap();
    assert!(app.controls.refresh_on_chapter_boundaries);
    app.dispatch_gesture_binding(Binding::ToggleRefreshOnChapterBoundaries, None)
        .unwrap();
    assert!(!app.controls.refresh_on_chapter_boundaries);

    app.dispatch_gesture_binding(Binding::SetNoRefreshOnSecondChapterPage(true), None)
        .unwrap();
    assert!(app.controls.no_refresh_on_second_chapter_page);
    app.dispatch_gesture_binding(Binding::ToggleNoRefreshOnSecondChapterPage, None)
        .unwrap();
    assert!(!app.controls.no_refresh_on_second_chapter_page);

    app.dispatch_gesture_binding(Binding::SetRefreshOnPagesWithImages(false), None)
        .unwrap();
    assert!(app.controls.no_refresh_on_pictures);
    app.dispatch_gesture_binding(Binding::ToggleRefreshOnPagesWithImages, None)
        .unwrap();
    assert!(!app.controls.no_refresh_on_pictures);

    app.dispatch_gesture_binding(Binding::SetRefreshOnChapterBoundaries(true), None)
        .unwrap();
    app.dispatch_gesture_binding(Binding::SetNoRefreshOnSecondChapterPage(true), None)
        .unwrap();
    app.dispatch_gesture_binding(Binding::SetRefreshOnPagesWithImages(false), None)
        .unwrap();
    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    assert!(reopened.controls.refresh_on_chapter_boundaries);
    assert!(reopened.controls.no_refresh_on_second_chapter_page);
    assert!(reopened.controls.no_refresh_on_pictures);
}

#[test]
fn page_overlap_style_dispatcher_binding_sets_and_persists_reflow_style() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let style = crate::PageOverlapStyle::DashedLine;
    let binding = Binding::SetPageOverlapStyle(style);
    let choices = app.gestures.choices(
        Gesture::TapTopRight,
        &app.book_shortcuts,
        &app.footer_presets,
        &app.available_fonts,
        app.selected_reading_font(),
        &app.dictionary_settings.presets,
    );
    assert!(choices.iter().any(|item| {
        item.title == "Page overlap: Dashed line"
            && matches!(
                item.action,
                Action::BindGesture(Gesture::TapTopRight, candidate) if candidate == binding
            )
    }));

    app.dispatch_gesture_binding(binding, None).unwrap();
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .page_overlap_style,
        style
    );
    // Book settings persist at the metadata checkpoint; save as the app does on exit.
    app.save().unwrap();
    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    assert_eq!(
        reopened
            .active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .page_overlap_style,
        style
    );
}

#[test]
fn reading_font_dispatcher_binding_selects_and_clears_a_per_book_font() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    fs::create_dir_all(&app.fonts_directory).unwrap();
    fs::copy(
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        app.fonts_directory.join("GestureFont.ttf"),
    )
    .unwrap();

    let gesture = Gesture::TapTopRight;
    app.activate(Action::Show(Screen::GestureBinding(gesture)))
        .unwrap();
    let font_id = crate::reading_fonts::dispatcher_binding_id("GestureFont.ttf");
    assert!(app.items().iter().any(|item| {
        matches!(
            item.action,
            Action::BindGesture(target, Binding::SetReadingFont(id))
                if target == gesture && id == font_id
        )
    }));
    app.gestures
        .set(gesture, Binding::SetReadingFont(font_id))
        .unwrap();
    let reopened = canvas_reader(&fixture);
    assert_eq!(
        reopened.gestures.get(gesture),
        Binding::SetReadingFont(font_id)
    );
    assert!(app.items().iter().any(|item| {
        item.detail.as_deref() == Some("Selected")
            && matches!(
                item.action,
                Action::BindGesture(target, Binding::SetReadingFont(id))
                    if target == gesture && id == font_id
            )
    }));

    assert!(
        app.dispatch_gesture_binding(Binding::SetReadingFont(font_id), None)
            .is_some()
    );
    let book = app.open_book_id().unwrap();
    assert_eq!(
        app.library
            .state(book)
            .unwrap()
            .preferences
            .font_file
            .as_deref(),
        Some("GestureFont.ttf")
    );

    assert!(
        app.dispatch_gesture_binding(Binding::DeviceFonts, None)
            .is_some()
    );
    assert_eq!(app.library.state(book).unwrap().preferences.font_file, None);

    fs::remove_file(app.fonts_directory.join("GestureFont.ttf")).unwrap();
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SetReadingFont(font_id), None),
        Some(Change::None)
    );

    let pdf = fixture.root.join("Fixed font argument.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut fixed_app = canvas_reader(&fixture);
    fixed_app.open_path(&pdf).unwrap();
    let fixed_screen = fixed_app.screen;
    assert_eq!(
        fixed_app.dispatch_gesture_binding(Binding::SetReadingFont(font_id), None),
        Some(Change::Partial)
    );
    assert_eq!(fixed_app.screen, fixed_screen);
}

#[test]
fn typography_language_dispatcher_binding_is_available_persisted_and_applied() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    let gesture = Gesture::TapTopRight;
    app.activate(Action::Show(Screen::GestureBinding(gesture)))
        .unwrap();
    let language_id = crate::typography_language::dispatcher_binding_id("ja");
    let binding = Binding::SetTypographyLanguage(language_id);
    assert!(app.items().iter().any(|item| {
        item.title == "Set typography language: Japanese"
            && matches!(item.action, Action::BindGesture(target, action) if target == gesture && action == binding)
    }));
    app.gestures.set(gesture, binding).unwrap();
    let reopened = canvas_reader(&fixture);
    assert_eq!(reopened.gestures.get(gesture), binding);

    assert!(matches!(
        app.dispatch_gesture_binding(binding, None),
        Some(Change::Full | Change::Partial)
    ));
    let book = app.open_book_id().unwrap();
    assert_eq!(
        app.library
            .state(book)
            .unwrap()
            .preferences
            .typography_language
            .as_deref(),
        Some("ja")
    );
    let mut restored = canvas_reader(&fixture);
    restored.open_path(&fixture.book).unwrap();
    let restored_book = restored.open_book_id().unwrap();
    assert_eq!(
        restored
            .library
            .state(restored_book)
            .unwrap()
            .preferences
            .typography_language
            .as_deref(),
        Some("ja")
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SetTypographyLanguage(u64::MAX), None),
        Some(Change::None)
    );

    let pdf = fixture.root.join("Fixed typography language.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut fixed_app = canvas_reader(&fixture);
    fixed_app.open_path(&pdf).unwrap();
    let fixed_screen = fixed_app.screen;
    assert_eq!(
        fixed_app.dispatch_gesture_binding(binding, None),
        Some(Change::Partial)
    );
    assert_eq!(fixed_app.screen, fixed_screen);
}

#[test]
fn bookmark_flipping_binding_browses_marks_and_restores_its_origin() {
    // Flipping stops at pages holding marks, so each mark sits on its own page
    // of a long chapter: a bookmark on the first page, a highlight in the
    // middle and a bookmark on the last page.
    let fixture = Fixture::new();
    let book = fixture.root.join("Long chapter.epub");
    fs::copy(crate::test_fixture("long-chapter.epub"), &book).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();

    let first = app.current_history_location().unwrap();
    app.add_bookmark().unwrap();
    let marked_page = {
        let reading = &mut app.active.as_mut().unwrap().reading;
        let pages = reading.probe.page_count();
        assert!(pages > 4, "the fixture chapter spans several pages");
        let page = pages / 2;
        let start = reading
            .probe
            .anchor_in(reading.probe.page_range(page))
            .unwrap();
        let mut end = start.clone();
        end.offset += 3;
        app.selection = reading.probe.select_range(&start, &end);
        assert!(app.selection.is_some());
        page
    };
    app.save_highlight(Some("Saved passage".into())).unwrap();
    app.activate(Action::LastPage).unwrap();
    let origin = app.current_history_location().unwrap();
    assert_ne!(origin.position, first.position);
    app.add_bookmark().unwrap();
    let history_before_flipping = app.back.clone();

    app.dispatch_gesture_binding(Binding::ToggleBookmarkFlipping, None)
        .unwrap();
    assert!(app.bookmark_flipping_origin.is_some());

    assert_eq!(app.input(Input::PageBack), Change::Partial);
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position().unwrap().page, marked_page);
    assert_eq!(app.back, history_before_flipping);

    assert_eq!(app.input(Input::PageBack), Change::Partial);
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position(), Some(first.position));
    assert_eq!(app.back, history_before_flipping);

    assert_eq!(app.input(Input::PageForward), Change::Partial);
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position().unwrap().page, marked_page);
    assert_eq!(app.back, history_before_flipping);

    assert_eq!(app.input(Input::PageForward), Change::Partial);
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position(), Some(origin.position.clone()));
    assert_eq!(app.back, history_before_flipping);

    assert_eq!(app.input(Input::Tap(28.0, 28.0)), Change::Partial);
    assert!(app.bookmark_flipping_origin.is_none());
    assert_eq!(app.current_history_location(), Some(origin.clone()));
    assert_eq!(app.back, history_before_flipping);
}

#[test]
fn fixed_bookmark_flipping_does_not_add_back_history() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Bookmark flipping.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();
    assert_eq!(app.fixed.as_ref().unwrap().reading.count(), 2);

    app.add_bookmark().unwrap();
    app.follow_fixed(1, None).unwrap();
    app.add_bookmark().unwrap();
    let origin = app.current_history_location().unwrap();
    let history_before_flipping = app.back.clone();

    app.dispatch_gesture_binding(Binding::ToggleBookmarkFlipping, None)
        .unwrap();
    // The bookmark search may finish in the background before the page redraws.
    assert!(matches!(
        app.input(Input::PageBack),
        Change::Partial | Change::None
    ));
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position().unwrap().page, 0);
    assert_eq!(app.back, history_before_flipping);

    // During flipping a fixed-page tap waits out the double-tap window (as in
    // KOReader's flipping mode) before the corner action runs.
    if app.input(Input::Tap(28.0, 28.0)) == Change::None
        && let Some(due) = app.deadline()
    {
        app.tick(due + Duration::from_secs(1));
    }
    assert_eq!(app.current_history_location(), Some(origin));
    assert_eq!(app.back, history_before_flipping);
}

#[test]
fn bookmark_flipping_preserves_an_already_active_page_flipping_mode() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Bookmark flipping in page mode.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();
    app.add_bookmark().unwrap();
    app.follow_fixed(1, None).unwrap();
    app.add_bookmark().unwrap();
    app.activate(Action::TogglePageFlipping).unwrap();

    let origin = app.current_history_location().unwrap();
    let history_before_flipping = app.back.clone();
    app.dispatch_gesture_binding(Binding::ToggleBookmarkFlipping, None)
        .unwrap();
    assert!(app.controls.page_flipping);
    assert!(app.page_flipping_origin.is_some());

    assert_eq!(app.input(Input::PageBack), Change::Partial);
    super::super::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.current_position().unwrap().page, 0);
    assert_eq!(app.back, history_before_flipping);

    // KOReader ignores the ordinary page-flipping toggle while bookmark
    // browsing is active; exiting restores the bookmark-mode entry page but
    // keeps the prior page-flipping mode enabled.
    app.activate(Action::TogglePageFlipping).unwrap();
    assert!(app.controls.page_flipping);
    app.dispatch_gesture_binding(Binding::ToggleBookmarkFlipping, None)
        .unwrap();
    assert!(app.bookmark_flipping_origin.is_none());
    assert!(app.controls.page_flipping);
    assert!(app.page_flipping_origin.is_some());
    assert_eq!(app.current_history_location(), Some(origin));
    assert_eq!(app.back, history_before_flipping);

    app.activate(Action::TogglePageFlipping).unwrap();
    assert!(!app.controls.page_flipping);
    assert!(app.page_flipping_origin.is_none());
}

#[test]
fn add_location_history_gesture_records_the_current_position_once() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let current = app.current_history_location().unwrap();

    assert_eq!(
        app.dispatch_gesture_binding(Binding::AddLocationToHistory, None),
        Some(Change::Partial)
    );
    assert_eq!(app.back.len(), 1);
    assert_eq!(app.back.last(), Some(&current));
    assert_eq!(app.current_history_location().as_ref(), Some(&current));
    assert_eq!(
        app.dispatch_gesture_binding(Binding::AddLocationToHistory, None),
        Some(Change::Partial)
    );
    assert_eq!(app.back.len(), 1); // duplicate locations are coalesced
}

#[test]
fn clear_location_history_gesture_keeps_the_current_reading_position() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let current = app.current_history_location().unwrap();
    app.back.push(current.clone());
    app.forward.push(current.clone());

    assert_eq!(
        app.dispatch_gesture_binding(Binding::ClearLocationHistory, None),
        Some(Change::Partial)
    );
    assert!(app.back.is_empty());
    assert!(app.forward.is_empty());
    assert_eq!(app.current_history_location().as_ref(), Some(&current));
}

#[test]
fn read_timer_dispatcher_bindings_open_start_restart_and_stop_the_timer() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();

    assert_eq!(
        app.dispatch_gesture_binding(Binding::ShowReadTimer, None),
        Some(Change::Partial)
    );
    assert!(app.read_alarm.modal());
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_TIMER_GESTURE_INTERVAL_SCREEN",
        false,
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::StartReadTimer, None),
        Some(Change::Partial)
    );
    assert!(app.read_alarm.modal()); // no saved interval: open its picker

    // Select a 12-minute interval through the same picker controls used by a reader.
    for _ in 0..12 {
        app.input(Input::Tap(1060.0, 770.0));
    }
    assert_eq!(app.input(Input::Tap(600.0, 970.0)), Change::Partial);
    app.show(Screen::BookTools);
    assert_eq!(
        app.dispatch_gesture_binding(Binding::StartReadTimerIfIdle, None),
        Some(Change::None)
    );
    assert_eq!(app.screen, Screen::BookTools);
    assert_eq!(
        app.dispatch_gesture_binding(Binding::StopReadTimer, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::StartReadTimerIfIdle, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::StopReadTimer, None),
        Some(Change::Partial)
    );
    app.notice = None;
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ShowReadAlarm, None),
        Some(Change::Partial)
    );
    assert!(app.read_alarm.modal());
    capture_test_screen(&app, &app.fonts, "READER_TIMER_GESTURE_ALARM_SCREEN", false);
}

#[test]
fn regional_zoom_gesture_toggles_a_text_block_and_restores_the_original_view() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Regional zoom.pdf");
    fs::write(&path, crate::fixed::tests::regional_zoom_document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&path).unwrap();

    let reading = &app.fixed.as_ref().unwrap().reading;
    let initial = reading.preferences();
    let (size, request) = reading.page_viewport().unwrap();
    let line = reading.page_text(0).unwrap().lines[0].bounds;
    let point = hayro::kurbo::Point::new(
        f64::from((line.x0 + line.x1) * 0.5 * size.0),
        f64::from((line.y0 + line.y1) * 0.5 * size.1),
    );
    let screen = request.page_to_viewport(size).unwrap() * point;
    crate::app::tests::capture_test_screen(&app, &app.fonts, "READER_REGIONAL_ZOOM_BEFORE", false);

    assert!(matches!(
        app.dispatch_gesture_binding(
            Binding::RegionalZoom,
            Some((screen.x as f32, screen.y as f32))
        ),
        Some(Change::Partial | Change::Full)
    ));
    let zoomed = app.fixed.as_ref().unwrap().reading.preferences();
    assert!(zoomed.precise_scale.is_some());
    assert_ne!(zoomed, initial);
    crate::app::tests::capture_test_screen(&app, &app.fonts, "READER_REGIONAL_ZOOM_AFTER", false);

    assert!(matches!(
        app.dispatch_gesture_binding(
            Binding::RegionalZoom,
            Some((screen.x as f32, screen.y as f32))
        ),
        Some(Change::Partial | Change::Full)
    ));
    // Leaving regional zoom returns to page fit, as KOReader does
    // (regional_zoom_exits_to_page_fit_as_koreader_does).
    let page_fit = crate::library::FixedPreferences {
        width_fit: false,
        content_fit: None,
        zoom_fit_axis: None,
        ..initial
    };
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences(), page_fit);
}

#[test]
fn page_flipping_double_tap_uses_regional_zoom_when_unassigned() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Page flipping double tap.pdf");
    fs::write(&path, crate::fixed::tests::regional_zoom_document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&path).unwrap();
    app.controls.page_flipping = true;

    let reading = &app.fixed.as_ref().unwrap().reading;
    let initial = reading.preferences();
    let (size, request) = reading.page_viewport().unwrap();
    let line = reading.page_text(0).unwrap().lines[0].bounds;
    let point = hayro::kurbo::Point::new(
        f64::from((line.x0 + line.x1) * 0.5 * size.0),
        f64::from((line.y0 + line.y1) * 0.5 * size.1),
    );
    let screen = request.page_to_viewport(size).unwrap() * point;
    let (x, y) = (screen.x as f32, screen.y as f32);

    assert_eq!(app.input(Input::Tap(x, y)), Change::None);
    assert!(matches!(
        app.input(Input::Tap(x, y)),
        Change::Partial | Change::Full
    ));
    let zoomed = app.fixed.as_ref().unwrap().reading.preferences();
    assert!(zoomed.precise_scale.is_some());
    assert_ne!(zoomed, initial);

    assert_eq!(app.input(Input::Tap(x, y)), Change::None);
    assert!(matches!(
        app.input(Input::Tap(x, y)),
        Change::Partial | Change::Full
    ));
    // Leaving regional zoom returns to page fit, as KOReader does
    // (regional_zoom_exits_to_page_fit_as_koreader_does).
    let page_fit = crate::library::FixedPreferences {
        width_fit: false,
        content_fit: None,
        zoom_fit_axis: None,
        ..initial
    };
    assert_eq!(app.fixed.as_ref().unwrap().reading.preferences(), page_fit);

    app.gestures
        .set(Gesture::DoubleTapTopLeft, Binding::Bookmarks)
        .unwrap();
    let (width, _) = ReadingViewport::PORTRAIT.dimensions();
    let height = ReadingViewport::PORTRAIT.page_height() as f32;
    let corner = (width as f32 * 0.25, height * 0.25);
    assert_eq!(app.input(Input::Tap(corner.0, corner.1)), Change::None);
    assert!(matches!(
        app.input(Input::Tap(corner.0, corner.1)),
        Change::Partial | Change::Full
    ));
    // A fixed-page document's bookmark list is its own screen.
    assert_eq!(app.screen, Screen::FixedBookmarks);
}

#[test]
fn panel_zoom_dispatcher_binding_toggles_the_current_fixed_book_preference() {
    let fixture = Fixture::new();
    let path = fixture.root.join("Panel zoom gesture.pdf");
    fs::write(&path, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&path).unwrap();

    let fixed = app.fixed.as_ref().unwrap();
    assert!(!fixed.reading.preferences().panel_zoom_is_enabled(false));

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::TogglePanelZoom, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .panel_zoom_is_enabled(false)
    );

    app.dispatch_gesture_binding(Binding::TogglePanelZoom, None)
        .unwrap();
    assert!(
        !app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .panel_zoom_is_enabled(false)
    );
}

#[test]
fn fixed_layout_gestures_toggle_pdf_scroll_and_comic_spreads_only_when_supported() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Scrolling gesture.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();

    assert!(!app.fixed.as_ref().unwrap().reading.is_continuous());
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ToggleContinuousScroll, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(app.fixed.as_ref().unwrap().reading.is_continuous());
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ToggleContinuousScroll, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(!app.fixed.as_ref().unwrap().reading.is_continuous());

    let comic = fixture.root.join("Spread gesture.cbz");
    fs::copy(crate::test_fixture("harbor-signals.cbz"), &comic).unwrap();
    app.open_path(&comic).unwrap();
    assert!(app.fixed.as_ref().unwrap().reading.supports_spreads());
    assert!(!app.fixed.as_ref().unwrap().reading.is_spread());
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ToggleTwoPageSpread, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(app.fixed.as_ref().unwrap().reading.is_spread());
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ToggleTwoPageSpread, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(!app.fixed.as_ref().unwrap().reading.is_spread());

    app.open_path(&fixture.book).unwrap();
    let before = app.current_position();
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ToggleContinuousScroll, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ToggleTwoPageSpread, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("This action isn't available in the current reading view")
    );
    assert_eq!(app.current_position(), before);
}

#[test]
fn unsupported_reading_actions_report_in_the_selected_interface_language() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.controls.interface_language = crate::app::interface_language::InterfaceLanguage::Vietnamese;

    assert_eq!(
        app.dispatch_gesture_binding(Binding::ToggleContinuousScroll, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("Tác vụ này không khả dụng trong chế độ đọc hiện tại")
    );
}

#[test]
fn fixed_page_zoom_modes_are_gesture_bindings_and_preserve_the_page() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Zoom gesture.pdf");
    fs::write(&pdf, crate::fixed::tests::regional_zoom_document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();
    let page = app.fixed.as_ref().unwrap().reading.page();

    for (binding, target) in [
        (
            Binding::ZoomToContent,
            Some(crate::library::FixedContentFit::Width),
        ),
        (Binding::ZoomToPage, None),
    ] {
        assert!(matches!(
            app.dispatch_gesture_binding(binding, None),
            Some(Change::Partial | Change::Full)
        ));
        assert_eq!(
            app.fixed
                .as_ref()
                .unwrap()
                .reading
                .preferences()
                .content_fit,
            target
        );
    }

    for (binding, fit) in [
        (
            Binding::FitContentFull,
            crate::library::FixedContentFit::Full,
        ),
        (
            Binding::FitContentWidth,
            crate::library::FixedContentFit::Width,
        ),
        (
            Binding::FitContentHeight,
            crate::library::FixedContentFit::Height,
        ),
    ] {
        assert!(matches!(
            app.dispatch_gesture_binding(binding, None),
            Some(Change::Partial | Change::Full)
        ));
        assert_eq!(
            app.fixed
                .as_ref()
                .unwrap()
                .reading
                .preferences()
                .content_fit,
            Some(fit)
        );
    }

    for (binding, axis) in [
        (
            Binding::ZoomToColumns,
            crate::library::FixedTileAxis::Columns,
        ),
        (Binding::ZoomToRows, crate::library::FixedTileAxis::Rows),
    ] {
        assert!(matches!(
            app.dispatch_gesture_binding(binding, None),
            Some(Change::Partial | Change::Full)
        ));
        assert_eq!(
            app.fixed
                .as_ref()
                .unwrap()
                .reading
                .preferences()
                .tile_zoom
                .unwrap()
                .axis,
            axis
        );
    }

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ManualZoom, None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .manual_zoom
    );
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), page);
    app.activate(Action::SetFixedZoomFactor(1_200)).unwrap();
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ChangeZoomFactor, None),
        Some(Change::None | Change::Partial | Change::Full)
    ));
    assert_eq!(
        app.screen,
        Screen::NumberingValue(NumberField::KoreaderZoomFactor)
    );
    assert_eq!(app.editor.text.iter().copied().collect::<String>(), "12.00");
    app.apply_numbering_input(NumberField::KoreaderZoomFactor)
        .unwrap();
    assert_eq!(
        app.fixed.as_ref().unwrap().reading.zoom_factor_hundredths(),
        1_200
    );
    app.dispatch_gesture_binding(Binding::ChangeZoomFactor, None)
        .unwrap();
    app.editor.text = "2.7".chars().collect();
    app.editor.caret = app.editor.text.len();
    app.apply_numbering_input(NumberField::KoreaderZoomFactor)
        .unwrap();
    assert_eq!(
        app.fixed.as_ref().unwrap().reading.zoom_factor_hundredths(),
        270
    );
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), page);

    app.show(Screen::NumberingValue(NumberField::KoreaderZoomFactor));
    app.editor.text = "10.1".chars().collect();
    app.editor.caret = app.editor.text.len();
    assert!(
        app.apply_numbering_input(NumberField::KoreaderZoomFactor)
            .is_err()
    );
    assert_eq!(
        app.fixed.as_ref().unwrap().reading.zoom_factor_hundredths(),
        270
    );
    app.dispatch_gesture_binding(Binding::ZoomToPage, None)
        .unwrap();
    capture_test_screen(&app, &app.fonts, "READER_GESTURE_FIXED_ZOOM_SCREEN", false);

    let comic = fixture.root.join("Spread zoom gesture.cbz");
    fs::copy(crate::test_fixture("harbor-signals.cbz"), &comic).unwrap();
    app.open_path(&comic).unwrap();
    app.dispatch_gesture_binding(Binding::ToggleTwoPageSpread, None)
        .unwrap();
    let spread_page = app.fixed.as_ref().unwrap().reading.page();
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ZoomToRows, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ManualZoom, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ChangeZoomFactor, None),
        Some(Change::Partial)
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("This action isn't available in the current reading view")
    );
    assert_eq!(app.fixed.as_ref().unwrap().reading.page(), spread_page);
}

#[test]
fn saved_footer_preset_gesture_tracks_renames_and_refuses_deleted_presets() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let saved_controls = crate::reading_controls::ReadingControls {
        status_bar: crate::reading_controls::StatusBar::PageNumbers,
        footer_horizontal_separator: true,
        ..app.controls
    };
    super::super::footer_presets::insert(
        &mut app.footer_presets,
        "Compact",
        saved_controls,
        None,
        super::super::footer_custom_text::Preference::default(),
    )
    .unwrap();
    let preset_id = app.footer_presets[0].id;
    super::super::footer_presets::rename(&mut app.footer_presets, 0, "Night").unwrap();
    app.controls = crate::reading_controls::ReadingControls {
        status_bar: crate::reading_controls::StatusBar::Minimal,
        footer_horizontal_separator: false,
        ..app.controls
    };
    let choices = app.gestures.choices(
        Gesture::TapTopLeft,
        &app.book_shortcuts,
        &app.footer_presets,
        &app.available_fonts,
        app.selected_reading_font(),
        &app.dictionary_settings.presets,
    );
    let choice = choices.iter().position(|item| {
        item.title == "Night"
            && matches!(
                item.action,
                Action::BindGesture(
                    Gesture::TapTopLeft,
                    Binding::FooterPreset(id)
                ) if id == preset_id
            )
    });
    let choice = choice.expect("renamed preset is shown as a gesture binding");
    app.show(Screen::GestureBinding(Gesture::TapTopLeft));
    app.list_page = choice / app.list_geometry().rows;
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_GESTURE_FOOTER_PRESET_SCREEN",
        false,
    );

    let position = app.current_position();
    app.show(Screen::Book);
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::FooterPreset(preset_id), None),
        Some(Change::Partial | Change::Full)
    ));
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(
        app.controls.status_bar,
        crate::reading_controls::StatusBar::PageNumbers
    );
    assert!(app.controls.footer_horizontal_separator);
    assert_eq!(app.current_position(), position);

    app.activate(Action::DeleteFooterPreset(0)).unwrap();
    assert_eq!(
        app.dispatch_gesture_binding(Binding::FooterPreset(preset_id), None),
        Some(Change::None)
    );
    assert_eq!(app.current_position(), position);
}

#[test]
fn saved_footer_preset_actions_are_available_to_multiswipes() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    super::super::footer_presets::insert(
        &mut app.footer_presets,
        "Evening",
        crate::reading_controls::ReadingControls::default(),
        None,
        super::super::footer_custom_text::Preference::default(),
    )
    .unwrap();
    let preset_id = app.footer_presets[0].id;
    app.activate(Action::Multiswipe(super::multiswipes::Command::Toggle))
        .unwrap();
    let shape = super::multiswipes::Shape::try_from("west east".to_owned()).unwrap();
    app.show(Screen::MultiswipeBinding(shape));
    assert!(app.items().iter().any(|item| {
        matches!(
            item.action,
            Action::Multiswipe(super::multiswipes::Command::Bind(
                _,
                Binding::FooterPreset(id)
            )) if id == preset_id
        )
    }));
    app.show(Screen::AddMultiswipeAction(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Evening"
            && matches!(
                item.action,
                Action::Multiswipe(super::multiswipes::Command::AddAction(
                    _,
                    Binding::FooterPreset(id)
                )) if id == preset_id
            )
    }));
}

#[test]
fn page_overlap_styles_are_available_to_multiswipes_and_action_chains() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.activate(Action::Multiswipe(super::multiswipes::Command::Toggle))
        .unwrap();
    let shape = super::multiswipes::Shape::try_from("west east".to_owned()).unwrap();
    let binding = Binding::SetPageOverlapStyle(crate::PageOverlapStyle::Arrow);

    app.show(Screen::MultiswipeBinding(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Page overlap: Arrow"
            && matches!(
                item.action,
                Action::Multiswipe(super::multiswipes::Command::Bind(_, candidate))
                    if candidate == binding
            )
    }));
    app.show(Screen::AddMultiswipeAction(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Page overlap: Arrow"
            && matches!(
                item.action,
                Action::Multiswipe(super::multiswipes::Command::AddAction(_, candidate))
                    if candidate == binding
            )
    }));
}

#[test]
fn book_style_preset_actions_are_available_to_multiswipes_and_chains() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.activate(Action::Multiswipe(super::multiswipes::Command::Toggle))
        .unwrap();
    let shape = super::multiswipes::Shape::try_from("west east".to_owned()).unwrap();
    let preset = crate::user_styles::preset("paragraph_whitespace").unwrap();
    let toggle = Binding::ToggleBookTweak(TweakId::new(&preset));
    let selection_action =
        Binding::SetHighlightAction(crate::reading_controls::SelectionLongPressAction::Translate);
    assert!(app
        .gestures
        .choices(
            Gesture::TapTopRight,
            &app.book_shortcuts,
            &app.footer_presets,
            &app.available_fonts,
            app.selected_reading_font(),
            &app.dictionary_settings.presets,
        )
        .iter()
        .any(|item| matches!(item.action, Action::BindGesture(_, binding) if binding == selection_action)));

    app.show(Screen::MultiswipeBinding(shape));
    let items = app.items();
    assert!(items.iter().any(|item| {
        item.title == toggle.label(&app.book_shortcuts)
            && matches!(item.action, Action::Multiswipe(super::multiswipes::Command::Bind(key, action)) if key == shape && action == toggle)
    }));
    assert!(items.iter().any(|item| {
        item.title == selection_action.label(&app.book_shortcuts)
            && matches!(item.action, Action::Multiswipe(super::multiswipes::Command::Bind(key, action)) if key == shape && action == selection_action)
    }));

    app.show(Screen::AddMultiswipeAction(shape));
    let items = app.items();
    assert!(items.iter().any(|item| {
        item.title == toggle.label(&app.book_shortcuts)
            && matches!(
                item.action,
                Action::Multiswipe(super::multiswipes::Command::AddAction(key, action))
                    if key == shape && action == toggle
            )
    }));
    assert!(items.iter().any(|item| {
        item.title == selection_action.label(&app.book_shortcuts)
            && matches!(item.action, Action::Multiswipe(super::multiswipes::Command::AddAction(key, action)) if key == shape && action == selection_action)
    }));
}

#[test]
fn bookmark_dispatcher_bindings_navigate_bookmarks_and_highlights() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let path = fixture.root.join("Bookmark navigation.txt");
    fs::write(
        &path,
        "A measured sentence for bookmark navigation.\n".repeat(1_000),
    )
    .unwrap();
    app.open_path(&path).unwrap();
    assert!(app.active.as_ref().unwrap().reading.probe.page_count() > 8);

    app.follow_reflow_page(0, 2).unwrap();
    app.activate(super::super::Action::AddBookmark).unwrap();
    app.follow_reflow_page(0, 6).unwrap();
    app.activate(super::super::Action::AddBookmark).unwrap();
    let highlight = {
        let reading = &app.active.as_ref().unwrap().reading;
        let start = reading
            .probe
            .matches("A measured sentence")
            .into_iter()
            .find(|anchor| reading.probe.page_for(anchor) == Some(7))
            .unwrap();
        let mut end = start.clone();
        end.offset += "A measured sentence".len();
        reading.probe.select_range(&start, &end).unwrap()
    };
    app.selection = Some(highlight);
    app.save_highlight(Some("Saved passage".into())).unwrap();
    app.follow_reflow_page(0, 3).unwrap();

    let next = app
        .dispatch_gesture_binding(Binding::NextBookmark, None)
        .unwrap();
    assert!(matches!(next, Change::Partial | Change::Full));
    crate::app::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.active.as_ref().unwrap().reading.page, 6);

    app.follow_reflow_page(0, 6).unwrap();
    let next_highlight = app
        .dispatch_gesture_binding(Binding::NextBookmark, None)
        .unwrap();
    assert!(matches!(next_highlight, Change::Partial | Change::Full));
    crate::app::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.active.as_ref().unwrap().reading.page, 7);

    app.follow_reflow_page(0, 8).unwrap();
    let previous = app
        .dispatch_gesture_binding(Binding::PreviousBookmark, None)
        .unwrap();
    assert!(matches!(previous, Change::Partial | Change::Full));
    crate::app::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.active.as_ref().unwrap().reading.page, 7);

    app.follow_reflow_page(0, 3).unwrap();
    let first = app
        .dispatch_gesture_binding(Binding::FirstBookmark, None)
        .unwrap();
    assert!(matches!(first, Change::Partial | Change::Full));
    crate::app::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.active.as_ref().unwrap().reading.page, 2);

    app.follow_reflow_page(0, 3).unwrap();
    let last = app
        .dispatch_gesture_binding(Binding::LastBookmark, None)
        .unwrap();
    assert!(matches!(last, Change::Partial | Change::Full));
    crate::app::page_bookmark_navigation::settle_page_bookmark_search(&mut app);
    assert_eq!(app.active.as_ref().unwrap().reading.page, 7);
}

#[test]
fn double_tap_page_jump_delays_single_taps_and_replays_them_at_timeout() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    app.controls.double_tap_page_jump = true;
    let before = app.active.as_ref().unwrap().reading.page;
    let (width, height) = ReadingViewport::PORTRAIT.dimensions();
    let point = (width as f32 - 24.0, height as f32 / 2.0);

    assert_eq!(app.input(Input::Tap(point.0, point.1)), Change::None);
    let pending = app.gestures.pending_double_tap.unwrap();
    assert_eq!(app.active.as_ref().unwrap().reading.page, before);
    // The replayed tap queues a page turn behind the refresh gap; apply it at its deadline.
    assert!(app.finish_double_tap(pending.deadline).is_some());
    if let Some(due) = app.deadline() {
        app.tick(due + std::time::Duration::from_secs(1));
    }
    assert!(app.active.as_ref().unwrap().reading.page > before);
}

#[test]
fn double_tap_uses_koreader_dpi_scaled_strict_per_axis_bounds() {
    let start = Instant::now();
    let deadline = start + Duration::from_millis(300);

    // KOReader scales its 50 px logical threshold to 93.75 px on the 300-DPI
    // Oasis 3 and checks each axis independently, not radial distance.
    assert!(within_double_tap_window(
        (0.0, 0.0),
        deadline,
        (90.0, 90.0),
        start + Duration::from_millis(299)
    ));
    assert!(!within_double_tap_window(
        (0.0, 0.0),
        deadline,
        (93.75, 0.0),
        start + Duration::from_millis(299)
    ));
    assert!(!within_double_tap_window(
        (0.0, 0.0),
        deadline,
        (0.0, 93.75),
        start + Duration::from_millis(299)
    ));
    assert!(!within_double_tap_window(
        (0.0, 0.0),
        deadline,
        (1.0, 1.0),
        deadline
    ));
}

#[test]
fn tap_interval_suppresses_only_nearby_repeats_inside_the_configured_window() {
    let fixture = Fixture::new();
    let mut bindings = GestureBindings::load(&fixture.state);
    let start = Instant::now();

    assert!(!bindings.suppress_bounced_tap(Input::Tap(200.0, 300.0), 100, start));
    assert!(bindings.suppress_bounced_tap(
        Input::Tap(225.0, 320.0),
        100,
        start + Duration::from_millis(99)
    ));
    // A suppressed bounce does not move the reference time forward.
    assert!(!bindings.suppress_bounced_tap(
        Input::Tap(200.0, 300.0),
        100,
        start + Duration::from_millis(100)
    ));
    // The scaled radius is checked strictly and independently on each axis.
    assert!(bindings.suppress_bounced_tap(
        Input::Tap(293.0, 300.0),
        100,
        start + Duration::from_millis(101)
    ));
    assert!(!bindings.suppress_bounced_tap(
        Input::Tap(293.75, 300.0),
        100,
        start + Duration::from_millis(102)
    ));
    assert!(!bindings.suppress_bounced_tap(Input::Sleep, 100, start + Duration::from_millis(102)));
    assert!(!bindings.suppress_bounced_tap(
        Input::Tap(200.0, 300.0),
        100,
        start + Duration::from_millis(103)
    ));
}

#[test]
fn keyboard_tap_interval_overrides_reading_interval_only_on_active_keyboard_keys() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    app.controls.tap_interval_ms = Some(500);
    app.controls.keyboard_tap_interval_ms = Some(150);

    app.show(Screen::Find);
    let keyboard = app.navigation_layout().keyboard().keyboard_area();
    let key = Input::Tap(
        (keyboard.x + keyboard.w / 2) as f32,
        (keyboard.y + keyboard.h / 2) as f32,
    );
    assert_eq!(app.tap_interval_for_input(key), 150);

    let above_keyboard = Input::Tap(
        (keyboard.x + keyboard.w / 2) as f32,
        (keyboard.y - 1) as f32,
    );
    assert_eq!(app.tap_interval_for_input(above_keyboard), 500);

    app.show(Screen::Book);
    assert_eq!(app.tap_interval_for_input(key), 500);
}

#[test]
fn selection_refresh_rate_limits_redraws_without_losing_elapsed_time() {
    let fixture = Fixture::new();
    let mut bindings = GestureBindings::load(&fixture.state);
    let start = Instant::now();

    assert!(bindings.selection_refresh_due(5, start));
    assert!(!bindings.selection_refresh_due(5, start + Duration::from_millis(199)));
    assert!(bindings.selection_refresh_due(5, start + Duration::from_millis(200)));
    assert!(bindings.selection_refresh_due(60, start + Duration::from_millis(217)));
    assert!(!bindings.selection_refresh_due(0, start + Duration::from_millis(218)));
    bindings.reset_selection_refresh();
    assert!(bindings.selection_refresh_due(5, start + Duration::from_millis(219)));
}

#[test]
fn reading_gesture_settings_expose_the_bounce_interval_editor() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.controls.tap_interval_ms = Some(250);
    app.show(Screen::Gestures);
    app.list_page = 0;
    assert_eq!(app.list_window().1[0].title, "Tap interval");
    capture_test_screen(
        &app,
        &app.fonts,
        "READER_GESTURE_TAP_INTERVAL_SCREEN",
        false,
    );
    let items = app.reading_gesture_items();
    let tap_interval = items
        .iter()
        .find(|item| item.title == "Tap interval")
        .unwrap();
    assert!(matches!(
        &tap_interval.action,
        Action::Show(Screen::NumberingValue(NumberField::TapInterval))
    ));
    assert_eq!(tap_interval.detail, Some("250 ms".into()));
    let keyboard_interval = items
        .iter()
        .find(|item| item.title == "Keyboard tap interval")
        .unwrap();
    assert!(matches!(
        &keyboard_interval.action,
        Action::Show(Screen::NumberingValue(NumberField::KeyboardTapInterval))
    ));
    assert_eq!(keyboard_interval.detail, Some("0 ms".into()));
    let refresh_rate = items
        .iter()
        .find(|item| item.title == "Text selection refresh rate")
        .unwrap();
    assert!(matches!(
        &refresh_rate.action,
        Action::Show(Screen::NumberingValue(NumberField::SelectionRefreshRate))
    ));
    assert_eq!(
        refresh_rate.detail,
        Some(format!(
            "{} Hz",
            crate::reading_controls::DEFAULT_SELECTION_REFRESH_RATE_HZ
        ))
    );
}

#[test]
fn double_tap_right_jumps_forward_ten_reflow_pages() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    app.controls.double_tap_page_jump = true;
    let reading = &app.active.as_ref().unwrap().reading;
    assert!(reading.probe.page_count() > 10);
    let (width, height) = ReadingViewport::PORTRAIT.dimensions();
    let point = (width as f32 * 0.75, height as f32 / 2.0);

    assert_eq!(app.input(Input::Tap(point.0, point.1)), Change::None);
    let change = app.input(Input::Tap(point.0, point.1));
    assert!(matches!(change, Change::Partial | Change::Full));
    assert_eq!(app.active.as_ref().unwrap().reading.page, 10);
}

#[test]
fn four_double_tap_corners_dispatch_independent_bindings() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    app.controls.double_tap_page_jump = false;
    let (width, _) = ReadingViewport::PORTRAIT.dimensions();
    let height = ReadingViewport::PORTRAIT.page_height() as f32;
    let cases = [
        (
            Gesture::DoubleTapTopLeft,
            Binding::GoTo,
            Screen::GoToPage,
            (width as f32 * 0.25, height * 0.25),
        ),
        (
            Gesture::DoubleTapTopRight,
            Binding::Find,
            Screen::Find,
            (width as f32 * 0.75, height * 0.25),
        ),
        (
            Gesture::DoubleTapBottomLeft,
            Binding::Contents,
            Screen::Contents,
            (width as f32 * 0.25, height * 0.75),
        ),
        (
            Gesture::DoubleTapBottomRight,
            Binding::Bookmarks,
            Screen::Bookmarks,
            (width as f32 * 0.75, height * 0.75),
        ),
    ];

    for (gesture, binding, expected_screen, (x, y)) in cases {
        app.gestures.set(gesture, binding).unwrap();
        app.show(Screen::Book);
        assert_eq!(app.input(Input::Tap(x, y)), Change::None);
        let change = app.input(Input::Tap(x, y));
        assert!(matches!(change, Change::Partial | Change::Full));
        assert_eq!(app.screen, expected_screen);
    }

    app.gestures
        .set(Gesture::DoubleTapLeft, Binding::GoTo)
        .unwrap();
    app.show(Screen::Book);
    let point = (width as f32 * 0.25, height * 0.25);
    assert_eq!(app.input(Input::Tap(point.0, point.1)), Change::None);
    assert!(matches!(
        app.input(Input::Tap(point.0, point.1)),
        Change::Partial | Change::Full
    ));
    assert_eq!(app.screen, Screen::GoToPage);
}

#[test]
fn corner_gestures_follow_screen_eighths_and_leave_exit_available() {
    for viewport in [ReadingViewport::PORTRAIT, ReadingViewport::LANDSCAPE] {
        let (width, height) = viewport.dimensions();
        let (width, height) = (width as f32, height as f32);
        assert_eq!(
            Gesture::touch(
                Input::LongTap(width / 8.0 - 1.0, height / 8.0 - 1.0),
                viewport
            ),
            Some(Gesture::HoldTopLeft)
        );
        assert_eq!(
            Gesture::touch(Input::LongTap(width / 8.0, height / 8.0 - 1.0), viewport),
            None
        );
        assert_eq!(
            Gesture::touch(Input::Tap(width * 0.875, height * 0.875), viewport),
            Some(Gesture::TapBottomRight)
        );
        assert_eq!(
            Gesture::touch(
                Input::LongTap(width * 0.875, height * 0.875 - 1.0),
                viewport
            ),
            None
        );
        assert_eq!(
            Gesture::touch(
                Input::LongTap(width - 1.0, viewport.page_height() as f32),
                viewport
            ),
            None
        );
    }
}

#[test]
fn multitouch_gestures_classify_reading_area_corners_and_koreader_directions() {
    let viewport = ReadingViewport::PORTRAIT;
    assert_eq!(
        Gesture::multi_touch(
            MultiTouch::TwoFingerTap {
                x: 20.0,
                y: 20.0,
                held_ms: 180,
                fallback_x: 20.0,
                fallback_y: 20.0,
            },
            viewport,
        ),
        Some(Gesture::TwoFingerTapTopLeft)
    );
    assert_eq!(
        Gesture::multi_touch(
            MultiTouch::TwoFingerTap {
                x: WIDTH as f32 - 20.0,
                y: viewport.page_height() as f32 + 1.0,
                held_ms: 180,
                fallback_x: WIDTH as f32 - 20.0,
                fallback_y: viewport.page_height() as f32 + 1.0,
            },
            viewport,
        ),
        None,
        "two-finger corner taps must leave the reading footer controls available"
    );
    assert_eq!(
        Gesture::multi_touch(
            MultiTouch::TwoFingerSwipe {
                dx: 180.0,
                dy: 4.0,
                start_x: 300.0,
                start_y: 400.0,
            },
            viewport,
        ),
        Some(Gesture::TwoFingerSwipeEast)
    );
    assert_eq!(
        Gesture::multi_touch(
            MultiTouch::TwoFingerSwipe {
                dx: 90.0,
                dy: -100.0,
                start_x: 300.0,
                start_y: 400.0,
            },
            viewport,
        ),
        Some(Gesture::TwoFingerSwipeNorthEast)
    );
    assert_eq!(
        Gesture::multi_touch(
            MultiTouch::TwoFingerSwipe {
                dx: 180.0,
                dy: 0.0,
                start_x: 300.0,
                start_y: 20.0,
            },
            viewport,
        ),
        Some(Gesture::TwoFingerSwipeEast),
        "KOReader registers two-finger swipes across the full screen"
    );
}

#[test]
fn multitouch_reader_defaults_match_stock_actions_and_custom_bindings_persist() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    assert_eq!(
        app.multi_touch_input(MultiTouch::TwoFingerSwipe {
            dx: 180.0,
            dy: 0.0,
            start_x: 300.0,
            start_y: 400.0,
        }),
        Change::Partial
    );
    assert_eq!(app.screen, Screen::Contents);

    app.show(Screen::Book);
    app.gestures
        .set(Gesture::TwoFingerSwipeEast, Binding::Bookmark)
        .unwrap();
    app.multi_touch_input(MultiTouch::TwoFingerSwipe {
        dx: 180.0,
        dy: 0.0,
        start_x: 300.0,
        start_y: 400.0,
    });
    assert!(app.page_is_bookmarked());

    app.touch_locked = true;
    app.show(Screen::Book);
    assert_eq!(
        app.multi_touch_input(MultiTouch::TwoFingerSwipe {
            dx: 0.0,
            dy: -180.0,
            start_x: 300.0,
            start_y: 400.0,
        }),
        Change::None
    );
    assert_eq!(app.screen, Screen::Book);
}

#[test]
fn spread_and_pinch_switch_fixed_zoom_targets_only_in_page_flipping_mode() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    // Reader opens documents from its library folder only, so copy the fixture there.
    let path = fixture.root.join("tilted-scan.pdf");
    fs::copy(crate::test_fixture("tilted-scan.pdf"), &path).unwrap();
    app.open_path(&path).unwrap();

    // Outside page flipping a spread zooms in by the gesture step (KOReader zooms paging
    // documents on spread), setting a manual zoom factor rather than the preset level.
    let factor_before = app
        .fixed
        .as_ref()
        .unwrap()
        .reading
        .preferences()
        .zoom_factor_hundredths;
    app.multi_touch_input(MultiTouch::Spread);
    let after = app.fixed.as_ref().unwrap().reading.preferences();
    assert_ne!(after.zoom_factor_hundredths, factor_before);
    assert!(after.manual_zoom);
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .content_fit
            .is_none()
    );

    app.controls.page_flipping = true;
    for (input, expected_content, expected_axis) in [
        (
            MultiTouch::DirectionalSpread {
                direction: MultiTouchDirection::Horizontal,
                distance: 220.0,
            },
            Some(crate::library::FixedContentFit::Width),
            Some(crate::library::FixedContentFit::Width),
        ),
        (
            MultiTouch::DirectionalSpread {
                direction: MultiTouchDirection::Vertical,
                distance: 220.0,
            },
            Some(crate::library::FixedContentFit::Height),
            Some(crate::library::FixedContentFit::Height),
        ),
        (
            MultiTouch::DirectionalSpread {
                direction: MultiTouchDirection::Diagonal,
                distance: 220.0,
            },
            Some(crate::library::FixedContentFit::Full),
            Some(crate::library::FixedContentFit::Full),
        ),
        (
            MultiTouch::DirectionalPinch {
                direction: MultiTouchDirection::Horizontal,
                distance: 220.0,
            },
            None,
            Some(crate::library::FixedContentFit::Width),
        ),
        (
            MultiTouch::DirectionalPinch {
                direction: MultiTouchDirection::Vertical,
                distance: 220.0,
            },
            None,
            Some(crate::library::FixedContentFit::Height),
        ),
        (
            MultiTouch::DirectionalPinch {
                direction: MultiTouchDirection::Diagonal,
                distance: 220.0,
            },
            None,
            Some(crate::library::FixedContentFit::Full),
        ),
    ] {
        assert!(matches!(
            app.multi_touch_input(input),
            Change::Partial | Change::Full
        ));
        assert_eq!(
            app.fixed
                .as_ref()
                .unwrap()
                .reading
                .preferences()
                .content_fit,
            expected_content,
            "{input:?}"
        );
        assert_eq!(
            app.fixed
                .as_ref()
                .unwrap()
                .reading
                .preferences()
                .zoom_fit_axis,
            expected_axis,
            "{input:?}"
        );
    }

    // A spread without a direction zooms to content along the current fit axis
    // (`set_content_fit_target`); the diagonal pinch above left that axis on Full.
    let axis = app
        .fixed
        .as_ref()
        .unwrap()
        .reading
        .preferences()
        .zoom_fit_axis;
    app.multi_touch_input(MultiTouch::Spread);
    assert_eq!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .content_fit,
        axis
    );
    app.multi_touch_input(MultiTouch::Pinch);
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .content_fit
            .is_none()
    );
}

#[test]
fn spread_and_pinch_font_steps_scale_by_axis_and_distance_like_koreader() {
    let viewport = ReadingViewport::PORTRAIT;
    let (width, height) = viewport.dimensions();
    let diagonal = (width as f32).hypot(height as f32);
    for (direction, distance) in [
        (MultiTouchDirection::Horizontal, width as f32 / 4.0),
        (MultiTouchDirection::Vertical, height as f32 / 4.0),
        (MultiTouchDirection::Diagonal, diagonal / 4.0),
    ] {
        assert_eq!(
            font_gesture_delta(
                MultiTouch::DirectionalSpread {
                    direction,
                    distance,
                },
                viewport,
            ),
            2
        );
    }
    assert_eq!(
        font_gesture_delta(
            MultiTouch::DirectionalPinch {
                direction: MultiTouchDirection::Horizontal,
                distance: width as f32 / 1_000.0,
            },
            viewport,
        ),
        0
    );
    assert_eq!(font_gesture_delta(MultiTouch::Spread, viewport), 1);
}

#[test]
fn always_active_gestures_persist_and_are_the_only_custom_actions_allowed_while_locked() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&long_plain_text(&fixture)).unwrap();
    app.show(Screen::Book);
    app.gestures
        .set(Gesture::TapTopLeft, Binding::Bookmark)
        .unwrap();
    app.touch_locked = true;

    assert_eq!(app.assigned_gesture(Input::Tap(20.0, 20.0), None), None);
    assert!(!app.page_is_bookmarked());

    app.gestures
        .toggle_always_active(Gesture::TapTopLeft)
        .unwrap();
    assert!(app.assigned_gesture(Input::Tap(20.0, 20.0), None).is_some());
    assert!(app.page_is_bookmarked());

    // Reload from the data folder the app uses (the state file's parent), not the file.
    let reopened = GestureBindings::load(fixture.state.parent().unwrap());
    assert!(reopened.is_always_active(Gesture::TapTopLeft));
}

#[test]
fn legacy_double_tap_binding_can_be_always_active_while_locked() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.gestures
        .set(Gesture::DoubleTapLeft, Binding::Bookmark)
        .unwrap();
    app.gestures
        .toggle_always_active(Gesture::DoubleTapLeft)
        .unwrap();
    app.touch_locked = true;

    assert!(app.double_tap_eligible(20.0, 20.0));

    app.gestures
        .set(Gesture::DoubleTapTopLeft, Binding::Bookmark)
        .unwrap();
    assert!(!app.double_tap_eligible(20.0, 20.0));
}

#[test]
fn multitouch_tap_uses_saved_stock_duration_boundaries() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.gestures
        .set(Gesture::TwoFingerTapTopRight, Binding::Bookmark)
        .unwrap();
    app.multi_touch_input(MultiTouch::TwoFingerTap {
        x: WIDTH as f32 - 20.0,
        y: 20.0,
        held_ms: 300,
        fallback_x: WIDTH as f32 / 2.0,
        fallback_y: crate::app::HEIGHT as f32 / 2.0,
    });
    assert!(!app.page_is_bookmarked());

    app.multi_touch_input(MultiTouch::TwoFingerTap {
        x: WIDTH as f32 - 20.0,
        y: 20.0,
        held_ms: 301,
        fallback_x: WIDTH as f32 / 2.0,
        fallback_y: crate::app::HEIGHT as f32 / 2.0,
    });
    assert!(!app.page_is_bookmarked());

    app.controls.two_finger_tap_duration_ms = Some(400);
    app.multi_touch_input(MultiTouch::TwoFingerTap {
        x: WIDTH as f32 - 20.0,
        y: 20.0,
        held_ms: 399,
        fallback_x: WIDTH as f32 / 2.0,
        fallback_y: crate::app::HEIGHT as f32 / 2.0,
    });
    assert!(app.page_is_bookmarked());
}

#[test]
fn two_finger_hold_binding_uses_the_saved_long_press_threshold() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.gestures
        .set(Gesture::TwoFingerHold, Binding::Bookmark)
        .unwrap();
    app.controls.long_press_interval_ms = Some(800);

    let input = |held_ms, y| MultiTouch::TwoFingerTap {
        x: WIDTH as f32 / 2.0,
        y,
        held_ms,
        fallback_x: WIDTH as f32 / 2.0,
        fallback_y: y,
    };

    app.multi_touch_input(input(
        800,
        ReadingViewport::PORTRAIT.page_height() as f32 + 1.0,
    ));
    assert!(!app.page_is_bookmarked());
    app.multi_touch_input(input(
        799,
        ReadingViewport::PORTRAIT.page_height() as f32 / 2.0,
    ));
    assert!(!app.page_is_bookmarked());
    // A 799 ms touch is a two-finger tap, whose default action opens book tools.
    assert_eq!(app.screen, Screen::BookTools);
    app.show(Screen::Book);
    app.multi_touch_input(input(
        800,
        ReadingViewport::PORTRAIT.page_height() as f32 / 2.0,
    ));
    assert!(app.page_is_bookmarked());
}

#[cfg(feature = "multi-touch")]
#[test]
fn live_two_finger_hold_dispatches_its_binding_at_the_saved_threshold() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.gestures
        .set(Gesture::TwoFingerHold, Binding::Bookmark)
        .unwrap();
    app.controls.long_press_interval_ms = Some(800);

    app.multi_touch_hold_input(MultiTouchHold {
        start: (WIDTH as f32 / 2.0, 400.0),
        end: (WIDTH as f32 / 2.0, 400.0),
        elapsed: Duration::from_millis(800),
        phase: MultiTouchHoldPhase::Start,
    });
    assert!(app.page_is_bookmarked());
}

#[test]
fn corner_gestures_claim_the_hold_once_and_yield_to_text_when_paused() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Corner text.html");
    fs::write(
        &book,
        "<html><head><title>Harbor chart</title><style>p { text-indent: 0; margin: 0; }</style></head><body><p>Corner words on the harbor chart.</p></body></html>",
    )
    .unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    let reading = &app.active.as_ref().unwrap().reading;
    let start = reading.probe.matches("Corner").remove(0);
    let mut end = start.clone();
    end.offset += "Corner".len();
    let selection = reading.probe.select_range(&start, &end).unwrap();
    let rect = reading.highlight_rects(&selection)[0];
    let x = (rect.x + rect.width / 2) as f32;
    let y = (rect.y + rect.height / 2) as f32;
    assert_eq!(
        Gesture::touch(Input::LongTap(x, y), ReadingViewport::PORTRAIT),
        Some(Gesture::HoldTopLeft),
        "held word center was ({x}, {y})"
    );
    let position = app.current_history_location();
    app.gestures
        .set(Gesture::HoldTopLeft, Binding::Contents)
        .unwrap();
    app.gestures
        .set(Gesture::TapTopLeft, Binding::GoTo)
        .unwrap();
    assert_eq!(app.input(Input::HoldStart(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::Contents);
    assert!(app.selection.is_none());
    assert_eq!(app.input(Input::HoldPan(x + 20.0, y)), Change::None);
    assert_eq!(app.input(release(x, y)), Change::None);
    assert_eq!(app.screen, Screen::Contents);
    assert_eq!(app.current_history_location(), position);

    app.show(Screen::Gestures);
    tap_contents_item(&mut app, "Ignore long-press on corners");
    assert!(app.controls.ignore_corner_holds);
    let mut portrait = adopt(&mut app, ReadingViewport::PORTRAIT, 1);
    capture(
        &app,
        &mut portrait,
        "corner-hold-gesture-settings.png",
        false,
    );
    drop(app);

    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    assert!(app.controls.ignore_corner_holds);
    app.controls.dictionary_on_single_word = Some(false);
    assert_eq!(app.input(Input::HoldStart(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.selection.as_ref().unwrap().text, "Corner");
    assert_eq!(app.input(release(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.selection.as_ref().unwrap().text, "Corner");
    let mut portrait = adopt(&mut app, ReadingViewport::PORTRAIT, 2);
    capture(
        &app,
        &mut portrait,
        "corner-hold-gesture-text-selection.png",
        false,
    );
    app.selection = None;
    assert_eq!(app.input(Input::Tap(x, y)), Change::Partial);
    assert_eq!(app.screen, Screen::GoToPage);
}

#[test]
fn corner_gestures_pause_on_pdf_without_rearming_or_claiming_an_old_release() {
    let fixture = Fixture::new();
    let book = fixture.root.join("Corner chart.pdf");
    fs::write(&book, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&book).unwrap();
    let mut landscape = adopt(&mut app, ReadingViewport::LANDSCAPE, 1);

    app.show(Screen::Gestures);
    tap_contents_item(&mut app, "Corner hold pause");
    assert_eq!(app.editor.string(), "10");
    capture(
        &app,
        &mut landscape,
        "landscape-corner-hold-pause.png",
        false,
    );
    let apply = key(&app, Key::Go, "Set");
    app.editor.text = "31".chars().collect();
    app.editor.caret = 2;
    tap(&mut app, apply);
    assert_eq!(
        app.screen,
        Screen::NumberingValue(super::super::NumberField::CornerHoldPause)
    );
    assert_eq!(corner_pause_seconds(&app.controls), 10);
    app.editor.text = "5".chars().collect();
    app.editor.caret = 1;
    tap(&mut app, apply);
    assert_eq!(app.screen, Screen::Gestures);
    assert_eq!(corner_pause_seconds(&app.controls), 5);
    app.show(Screen::Fixed);
    app.gestures
        .set(Gesture::TapTopRight, Binding::PauseCornerHolds)
        .unwrap();
    app.gestures
        .set(Gesture::HoldTopLeft, Binding::Contents)
        .unwrap();
    let before = app.current_history_location();
    let before_activation = Instant::now();
    let pause = Input::Tap(
        ReadingViewport::LANDSCAPE.dimensions().0 as f32 - 20.0,
        20.0,
    );
    assert_eq!(app.input(pause), Change::Partial);
    let until = app.gestures.corner_pause_until.unwrap();
    assert!(until >= before_activation + Duration::from_secs(5));
    assert!(until <= Instant::now() + Duration::from_secs(5));
    assert_eq!(app.input(pause), Change::None);
    assert_eq!(app.gestures.corner_pause_until, Some(until));
    assert!(
        app.gestures
            .corner_holds_paused(&app.controls, until - Duration::from_millis(1))
    );
    assert!(!app.gestures.corner_holds_paused(&app.controls, until));
    assert_eq!(app.current_history_location(), before);
    app.input(Input::HoldStart(20.0, 20.0));
    app.gestures.corner_pause_until = Some(Instant::now() - Duration::from_millis(1));
    app.input(release(20.0, 20.0));
    assert_eq!(app.screen, Screen::Fixed);
    assert_eq!(app.current_history_location(), before);
    assert_eq!(app.input(Input::HoldStart(20.0, 20.0)), Change::Partial);
    assert_eq!(app.screen, Screen::FixedContents);
    assert_eq!(app.input(release(20.0, 20.0)), Change::None);

    let reopened = canvas_reader(&fixture);
    assert_eq!(corner_pause_seconds(&reopened.controls), 5);
    assert!(reopened.gestures.corner_pause_until.is_none());
}

#[test]
fn assigned_reading_size_and_mode_gestures_preserve_location_and_reopen() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    app.activate(Action::Text(crate::Settings {
        font_size: 42.0,
        logical_font_size: None,
        ..settings
    }))
    .unwrap();
    let initial = app.active.as_ref().unwrap().reading.anchor().unwrap();
    let scale = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_scale;
    app.gestures
        .set(Gesture::TapTopLeft, Binding::IncreaseFont)
        .unwrap();
    app.gestures
        .set(Gesture::TapTopRight, Binding::DecreaseFont)
        .unwrap();
    app.gestures
        .set(Gesture::TapBottomLeft, Binding::TogglePageScroll)
        .unwrap();
    app.input(Input::Tap(5.0, 5.0));
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .font_size,
        (42.0 + scale.physical_delta(0.5)).clamp(20.0, 100.0)
    );
    assert_eq!(
        app.active.as_ref().unwrap().reading.anchor(),
        Some(initial.clone())
    );
    app.input(Input::Tap(
        app.reading_viewport().dimensions().0 as f32 - 5.0,
        5.0,
    ));
    assert!(
        (app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .font_size
            - 42.0)
            .abs()
            < 0.001
    );
    let y = app.reading_viewport().page_height() as f32 - 10.0;
    app.input(Input::Tap(5.0, y));
    assert!(app.active.as_ref().unwrap().reading.config.scroll);
    assert_eq!(app.active.as_ref().unwrap().reading.anchor(), Some(initial));
    app.save().unwrap();
    drop(app);
    let mut reopened = canvas_reader(&fixture);
    reopened.open_path(&fixture.book).unwrap();
    assert!(reopened.active.as_ref().unwrap().reading.config.scroll);
    assert_eq!(
        reopened.gestures.get(Gesture::TapTopLeft),
        Binding::IncreaseFont
    );
    assert_eq!(
        reopened.gestures.get(Gesture::TapTopRight),
        Binding::DecreaseFont
    );
    assert_eq!(
        reopened.gestures.get(Gesture::TapBottomLeft),
        Binding::TogglePageScroll
    );
    reopened.show(Screen::GestureBinding(Gesture::TapTopLeft));
    let index = reopened
        .gestures
        .choices(
            Gesture::TapTopLeft,
            &reopened.book_shortcuts,
            &reopened.footer_presets,
            &reopened.available_fonts,
            reopened.selected_reading_font(),
            &reopened.dictionary_settings.presets,
        )
        .iter()
        .position(|item| item.title == "Increase font size")
        .unwrap();
    reopened.list_page = index / reopened.list_geometry().rows;
    crate::app::tests::capture_test_screen(
        &reopened,
        &[crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        "READER_GESTURE_READING_ACTIONS_FRAME",
        false,
    );
}

#[test]
fn assigned_reflow_actions_do_not_turn_or_mutate_fixed_page_documents() {
    let fixture = Fixture::new();
    let source = fixture.root.join("Gesture.pdf");
    let original = crate::fixed::tests::document();
    fs::write(&source, &original).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&source).unwrap();
    let before = app.current_position();
    app.gestures
        .set(Gesture::TapTopLeft, Binding::IncreaseFont)
        .unwrap();
    app.gestures
        .set(Gesture::TapTopRight, Binding::TogglePageScroll)
        .unwrap();
    app.input(Input::Tap(5.0, 5.0));
    app.input(Input::Tap(
        app.reading_viewport().dimensions().0 as f32 - 5.0,
        5.0,
    ));
    assert_eq!(app.current_position(), before);
    assert!(app.fixed.is_some());
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn reflow_scan_binding_opens_the_recognized_text_flow() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Gesture scan.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();

    let fixed = &mut app.fixed.as_mut().unwrap().reading;
    let mut text = fixed.page_text(0).unwrap();
    text.words.truncate(1);
    text.lines.clear();
    text.text.truncate(text.words[0].bytes.end);
    fixed.remember_ocr(0, "eng", text).unwrap();

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::ReflowScan, None),
        Some(Change::Partial | Change::Full)
    ));
    assert_eq!(app.screen, Screen::ReadFixedText);
}

#[test]
fn fixed_scan_dispatcher_bindings_set_ocr_and_deskew_preferences() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Gesture scan controls.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();

    for binding in [
        Binding::SetForceOcr(true),
        Binding::SetForceOcr(false),
        Binding::SetScanStraighten(0),
        Binding::SetScanStraighten(5),
        Binding::SetScanStraighten(10),
        Binding::SetScanStraighten(15),
        Binding::SetScanStraighten(25),
    ] {
        assert!(binding.profile_eligible());
        let encoded = serde_json::to_vec(&binding).unwrap();
        assert_eq!(
            serde_json::from_slice::<Binding>(&encoded).unwrap(),
            binding
        );
        assert!(
            Binding::ALL
                .iter()
                .any(|(candidate, _)| *candidate == binding)
        );
    }
    assert!(!Binding::SetScanStraighten(26).valid_argument());
    assert!(!Binding::SetScanStraighten(7).valid_argument());

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetForceOcr(true), None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(app.fixed.as_ref().unwrap().reading.preferences().force_ocr);
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetForceOcr(false), None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(!app.fixed.as_ref().unwrap().reading.preferences().force_ocr);
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetScanStraighten(5), None),
        Some(Change::Partial | Change::Full)
    ));
    assert_eq!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .straighten_limit,
        5
    );
}

#[test]
fn fixed_zoom_overlap_dispatcher_presets_apply_and_persist_independently() {
    let fixture = Fixture::new();
    let pdf = fixture.root.join("Gesture zoom overlap.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    let mut app = canvas_reader(&fixture);
    app.open_path(&pdf).unwrap();

    for percent in [0, 12, 24, 36, 48, 60, 72, 84] {
        for binding in [
            Binding::SetZoomOverlapHorizontal(percent),
            Binding::SetZoomOverlapVertical(percent),
        ] {
            assert!(binding.valid_argument());
            assert!(binding.profile_eligible());
            assert!(Binding::ALL.iter().any(|(choice, _)| *choice == binding));
            let encoded = serde_json::to_vec(&binding).unwrap();
            assert_eq!(
                serde_json::from_slice::<Binding>(&encoded).unwrap(),
                binding
            );
        }
    }
    assert!(Binding::SetZoomOverlapHorizontal(6).valid_argument());
    assert!(!Binding::SetZoomOverlapHorizontal(85).valid_argument());
    assert!(!Binding::SetZoomOverlapVertical(90).valid_argument());

    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetZoomOverlapHorizontal(61), None),
        Some(Change::Partial | Change::Full)
    ));
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetZoomOverlapVertical(7), None),
        Some(Change::Partial | Change::Full)
    ));
    let preferences = app.fixed.as_ref().unwrap().reading.preferences();
    assert_eq!(preferences.zoom_overlap_h, Some(61));
    assert_eq!(preferences.zoom_overlap_v, Some(7));
}

#[test]
fn a_style_tweak_binding_round_trips_and_refuses_an_unknown_preset() {
    let preset = crate::user_styles::preset("paragraph_whitespace").unwrap();
    let binding = Binding::StyleTweak(TweakId::new(&preset));
    let saved = serde_json::to_string(&binding).unwrap();
    assert_eq!(serde_json::from_str::<Binding>(&saved).unwrap(), binding);
    assert!(matches!(binding, Binding::StyleTweak(id) if id.id() == "paragraph_whitespace"));
    let toggle = Binding::ToggleBookTweak(TweakId::new(&preset));
    let saved = serde_json::to_string(&toggle).unwrap();
    assert_eq!(serde_json::from_str::<Binding>(&saved).unwrap(), toggle);
    let selection =
        Binding::SetHighlightAction(crate::reading_controls::SelectionLongPressAction::Search);
    let saved = serde_json::to_string(&selection).unwrap();
    assert_eq!(serde_json::from_str::<Binding>(&saved).unwrap(), selection);
    assert!(serde_json::from_str::<Binding>("{\"style_tweak\":\"no_such_tweak\"}").is_err());
    assert!(serde_json::from_str::<Binding>("{\"toggle_book_tweak\":\"no_such_tweak\"}").is_err());
}

#[test]
fn exact_line_spacing_is_assignable_from_a_gesture_and_saved_per_book_without_opening_layout() {
    let fixture = Fixture::new();
    let gesture = Gesture::TapBottomLeft;
    let field = NumberField::GestureLineSpacing(PageJumpTarget::Gesture(gesture));
    let mut app = canvas_reader(&fixture);
    app.show(Screen::GestureBinding(gesture));
    assert!(app.items().iter().any(|item| {
        item.title == "Set line spacing…"
            && matches!(
                item.action,
                Action::Show(Screen::NumberingValue(NumberField::GestureLineSpacing(target)))
                    if target == PageJumpTarget::Gesture(gesture)
            )
    }));
    app.show(Screen::NumberingValue(field));
    app.editor.text = "49".chars().collect();
    assert!(app.apply_numbering_input(field).is_err());
    app.editor.text = "201".chars().collect();
    assert!(app.apply_numbering_input(field).is_err());
    app.editor.text = "137".chars().collect();
    app.apply_numbering_input(field).unwrap();
    assert_eq!(app.gestures.get(gesture), Binding::SetLineSpacing(137));

    let book = fixture.root.join("Long Chapter.epub");
    fs::write(
        &book,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    app.open_path(&book).unwrap();
    app.follow_reflow_page(0, 1).unwrap();
    let active = app.active.as_ref().unwrap();
    let owner = active.id;
    let anchor = crate::app::position(&active.reading).anchor;
    let panel = app.reading_panel;
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetLineSpacing(137), None),
        Some(Change::Partial | Change::Full)
    ));
    let active = app.active.as_ref().unwrap();
    assert_eq!(active.id, owner);
    assert_eq!(
        active
            .reading
            .config
            .settings
            .effective_line_spacing_percent(),
        137
    );
    assert_eq!(crate::app::position(&active.reading).anchor, anchor);
    assert_eq!(app.reading_panel, panel);

    let mut reopened = canvas_reader(&fixture);
    assert_eq!(reopened.gestures.get(gesture), Binding::SetLineSpacing(137));
    reopened.open_path(&book).unwrap();
    assert_eq!(
        reopened
            .active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .effective_line_spacing_percent(),
        137
    );
}

#[test]
fn exact_line_spacing_arguments_are_available_to_sequences_and_multiswipes() {
    use super::multiswipes::{Command, Shape};

    let fixture = Fixture::new();
    let gesture = Gesture::TapTopRight;
    let mut app = canvas_reader(&fixture);
    app.gestures
        .add_sequence_action(gesture, Binding::Next)
        .unwrap();
    let sequence_choices = app.gestures.sequence_choices(
        gesture,
        Some(0),
        &app.book_shortcuts,
        &app.footer_presets,
        &app.available_fonts,
        app.selected_reading_font(),
        &app.dictionary_settings.presets,
    );
    let sequence_field =
        NumberField::GestureLineSpacing(PageJumpTarget::GestureSequence(gesture, 0));
    assert!(sequence_choices.iter().any(|item| {
        item.title == "Set line spacing…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == sequence_field)
    }));
    app.show(Screen::NumberingValue(sequence_field));
    app.editor.text = "132".chars().collect();
    app.apply_numbering_input(sequence_field).unwrap();
    assert_eq!(
        app.gestures.sequence_action(gesture, 0),
        Some(Binding::SetLineSpacing(132))
    );
    let sequence_font_add =
        NumberField::GestureFontSize(PageJumpTarget::GestureSequenceAdd(gesture));
    assert!(
        app.gestures
            .sequence_choices(
                gesture,
                None,
                &app.book_shortcuts,
                &app.footer_presets,
                &app.available_fonts,
                app.selected_reading_font(),
                &app.dictionary_settings.presets,
            )
            .iter()
            .any(|item| {
                item.title == "Add font size action…"
                    && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == sequence_font_add)
            })
    );
    app.show(Screen::NumberingValue(sequence_font_add));
    app.editor.text = "15.5".chars().collect();
    app.apply_numbering_input(sequence_font_add).unwrap();
    assert_eq!(
        app.gestures.sequence_action(gesture, 1),
        Some(Binding::SetFontSize(155))
    );

    app.activate(Action::Multiswipe(Command::Toggle)).unwrap();
    let shape = Shape::try_from("west east".to_owned()).unwrap();
    app.show(Screen::MultiswipeBinding(shape));
    let binding_field = NumberField::GestureLineSpacing(PageJumpTarget::MultiswipeBinding(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Set line spacing…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == binding_field)
    }));
    app.show(Screen::NumberingValue(binding_field));
    app.editor.text = "141".chars().collect();
    app.apply_numbering_input(binding_field).unwrap();
    assert_eq!(
        app.gestures.multiswipes.configured_binding(shape),
        Some(Binding::SetLineSpacing(141))
    );
    let font_binding = NumberField::GestureFontSize(PageJumpTarget::MultiswipeBinding(shape));
    // Applying a value returns from the editor; reopen the shape's action list.
    app.show(Screen::MultiswipeBinding(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Set font size…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == font_binding)
    }));
    app.show(Screen::NumberingValue(font_binding));
    app.editor.text = "16.4".chars().collect();
    app.apply_numbering_input(font_binding).unwrap();
    assert_eq!(
        app.gestures.multiswipes.configured_binding(shape),
        Some(Binding::SetFontSize(164))
    );

    app.show(Screen::AddMultiswipeAction(shape));
    let add_field = NumberField::GestureLineSpacing(PageJumpTarget::MultiswipeAddAction(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Set line spacing…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == add_field)
    }));
    app.show(Screen::NumberingValue(add_field));
    app.editor.text = "155".chars().collect();
    app.apply_numbering_input(add_field).unwrap();
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 1),
        Some(Binding::SetLineSpacing(155))
    );

    let edit_field = NumberField::GestureLineSpacing(PageJumpTarget::MultiswipeAction(shape, 1));
    app.show(Screen::EditMultiswipeAction(shape, 1));
    assert!(app.items().iter().any(|item| {
        item.title == "Change line spacing…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == edit_field)
    }));
    app.show(Screen::NumberingValue(edit_field));
    app.editor.text = "166".chars().collect();
    app.apply_numbering_input(edit_field).unwrap();
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 1),
        Some(Binding::SetLineSpacing(166))
    );
    app.show(Screen::AddMultiswipeAction(shape));
    let add_font_action = NumberField::GestureFontSize(PageJumpTarget::MultiswipeAddAction(shape));
    assert!(app.items().iter().any(|item| {
        item.title == "Set font size…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == add_font_action)
    }));
    app.show(Screen::NumberingValue(add_font_action));
    app.editor.text = "18.7".chars().collect();
    app.apply_numbering_input(add_font_action).unwrap();
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 2),
        Some(Binding::SetFontSize(187))
    );
    let edit_font_action = NumberField::GestureFontSize(PageJumpTarget::MultiswipeAction(shape, 2));
    app.show(Screen::EditMultiswipeAction(shape, 2));
    assert!(app.items().iter().any(|item| {
        item.title == "Change font size…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == edit_font_action)
    }));
    app.show(Screen::NumberingValue(edit_font_action));
    app.editor.text = "18.9".chars().collect();
    app.apply_numbering_input(edit_font_action).unwrap();
    assert_eq!(
        app.gestures.multiswipes.action_binding(shape, 2),
        Some(Binding::SetFontSize(189))
    );
}

#[test]
fn absolute_font_size_is_assignable_and_applies_anchored_per_book_reflow() {
    let fixture = Fixture::new();
    let gesture = Gesture::TapBottomLeft;
    let field = NumberField::GestureFontSize(PageJumpTarget::Gesture(gesture));
    let mut app = canvas_reader(&fixture);
    app.show(Screen::GestureBinding(gesture));
    assert!(app.items().iter().any(|item| {
        item.title == "Set font size…" && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == field)
    }));
    app.show(Screen::NumberingValue(field));
    app.editor.text = "11.9".chars().collect();
    assert!(app.apply_numbering_input(field).is_err());
    app.editor.text = "255.1".chars().collect();
    assert!(app.apply_numbering_input(field).is_err());
    app.editor.text = "14.5".chars().collect();
    app.apply_numbering_input(field).unwrap();
    assert_eq!(app.gestures.get(gesture), Binding::SetFontSize(145));

    let book = fixture.root.join("Long Chapter.epub");
    fs::write(
        &book,
        include_bytes!("../../../tests/fixtures/long-chapter.epub"),
    )
    .unwrap();
    app.open_path(&book).unwrap();
    app.follow_reflow_page(0, 1).unwrap();
    let active = app.active.as_ref().unwrap();
    let owner = active.id;
    let anchor = crate::app::position(&active.reading).anchor;
    let panel = app.reading_panel;
    assert!(matches!(
        app.dispatch_gesture_binding(Binding::SetFontSize(145), None),
        Some(Change::Partial | Change::Full)
    ));
    let active = app.active.as_ref().unwrap();
    assert_eq!(active.id, owner);
    assert_eq!(active.reading.config.settings.logical_font_size, Some(14.5));
    assert_eq!(crate::app::position(&active.reading).anchor, anchor);
    assert_eq!(app.reading_panel, panel);

    let mut reopened = canvas_reader(&fixture);
    assert_eq!(reopened.gestures.get(gesture), Binding::SetFontSize(145));
    reopened.open_path(&book).unwrap();
    assert_eq!(
        reopened
            .active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .logical_font_size,
        Some(14.5)
    );
}

#[test]
fn page_button_corner_hold_and_touch_lock_bindings_change_their_settings() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    assert!(!app.controls.invert_page_turn_buttons);
    app.dispatch_gesture_binding(Binding::SwapPageTurnButtons, None)
        .unwrap();
    assert!(app.controls.invert_page_turn_buttons);
    app.dispatch_gesture_binding(Binding::SwapPageTurnButtons, None)
        .unwrap();
    assert!(!app.controls.invert_page_turn_buttons);
    app.dispatch_gesture_binding(Binding::SetPageTurnButtons(true), None)
        .unwrap();
    app.dispatch_gesture_binding(Binding::SetPageTurnButtons(true), None)
        .unwrap();
    assert!(app.controls.invert_page_turn_buttons);
    app.dispatch_gesture_binding(Binding::SetPageTurnButtons(false), None)
        .unwrap();
    assert!(!app.controls.invert_page_turn_buttons);

    let corners = app.controls.ignore_corner_holds;
    app.dispatch_gesture_binding(Binding::ToggleCornerHolds, None)
        .unwrap();
    assert_eq!(app.controls.ignore_corner_holds, !corners);

    assert!(!app.touch_locked);
    app.dispatch_gesture_binding(Binding::LockTouch, None)
        .unwrap();
    assert!(app.touch_locked);
    assert_eq!(app.screen, Screen::Book);
}

#[test]
fn orientation_and_exit_bindings_follow_the_menu_actions() {
    use crate::reading_controls::ReadingOrientation;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    // No accepted viewport yet, so no landscape layout: landscape is unavailable.
    assert!(!app.landscape_choices_available());
    app.dispatch_gesture_binding(
        Binding::SetOrientation(ReadingOrientation::LandscapeLeft),
        None,
    )
    .unwrap();
    assert_eq!(
        app.reading_orientation(),
        ReadingOrientation::FollowLauncher
    );
    assert_eq!(
        app.dispatch_gesture_binding(Binding::Exit, None),
        Some(Change::Exit)
    );
}

#[test]
fn fixed_page_setting_bindings_report_unavailable_in_a_reflowable_book() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let controls = app.controls;
    for binding in [
        Binding::SetFixedDither(true),
        Binding::SetFixedPageGap(24),
        Binding::SetScanContrast(15),
        Binding::SetCropMargin(25),
    ] {
        assert!(app.dispatch_gesture_binding(binding, None).is_some());
        assert_eq!(app.screen, Screen::Book, "{binding:?}");
        assert_eq!(app.controls, controls, "{binding:?}");
    }
}

#[test]
fn fixed_page_dithering_binding_sets_the_pdf_preference() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Dithering binding.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    let dither = |app: &Reader| app.fixed.as_ref().unwrap().reading.preferences().dither;
    app.dispatch_gesture_binding(Binding::SetFixedDither(true), None)
        .unwrap();
    assert!(dither(&app));
    app.dispatch_gesture_binding(Binding::SetFixedDither(false), None)
        .unwrap();
    assert!(!dither(&app));
}

#[test]
fn reflow_layout_bindings_apply_and_keep_the_choice_with_the_book() {
    use crate::library::{FixedReflowColumns, FixedReflowSpacing};
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    // A reflowable book has no reflow view: the choices are unavailable.
    assert!(
        app.dispatch_gesture_binding(Binding::SetReflowSpacing(FixedReflowSpacing::Large), None)
            .is_some()
    );
    assert!(app.text_flow.is_none());

    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Reflow layout binding.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    app.dispatch_gesture_binding(Binding::ToggleReflow, None)
        .unwrap();
    let flow = |app: &Reader| app.text_flow.as_ref().unwrap().preferences();
    assert!(!app.text_flow.as_ref().unwrap().is_scan());
    assert_eq!(flow(&app).spacing, FixedReflowSpacing::Medium);
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SetReflowSpacing(FixedReflowSpacing::Large), None),
        Some(Change::Full)
    );
    assert_eq!(flow(&app).spacing, FixedReflowSpacing::Large);
    assert_eq!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .fixed_reflow_spacing,
        Some(FixedReflowSpacing::Large)
    );
    // A text PDF keeps its own reflow direction.
    app.dispatch_gesture_binding(
        Binding::SetReflowDirection(crate::library::FixedReflowDirection::RightToLeft),
        None,
    )
    .unwrap();
    assert_eq!(
        flow(&app).text_direction,
        crate::library::FixedTextReflowDirection::RightToLeft
    );
    // Choosing the current value changes nothing.
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SetReflowSpacing(FixedReflowSpacing::Large), None),
        Some(Change::None)
    );
    // Columns exist only when reflowing a scanned page.
    let columns = flow(&app).columns;
    app.dispatch_gesture_binding(Binding::SetReflowColumns(FixedReflowColumns::Three), None)
        .unwrap();
    assert_eq!(flow(&app).columns, columns);
}

#[test]
fn set_reflow_binding_turns_reflow_on_and_off_without_toggling_twice() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Set reflow binding.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    let on = |app: &Reader| {
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .fixed_text_reflow
    };
    assert!(!on(&app));
    app.dispatch_gesture_binding(Binding::SetReflow(true), None)
        .unwrap();
    assert!(on(&app) && app.text_flow.is_some());
    assert_eq!(
        app.dispatch_gesture_binding(Binding::SetReflow(true), None),
        Some(Change::None)
    );
    assert!(on(&app));
    app.dispatch_gesture_binding(Binding::SetReflow(false), None)
        .unwrap();
    assert!(!on(&app));
}

#[test]
fn refresh_rate_bindings_set_day_night_or_both() {
    use crate::reading_controls::PageRefresh;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::SetNightPageRefresh(PageRefresh::EveryPage), None)
        .unwrap();
    assert_eq!(
        app.controls.night_page_refresh,
        Some(PageRefresh::EveryPage)
    );
    app.dispatch_gesture_binding(Binding::SetDayPageRefresh(PageRefresh::EveryChapter), None)
        .unwrap();
    assert_eq!(app.controls.page_refresh, PageRefresh::EveryChapter);
    assert_eq!(
        app.controls.night_page_refresh,
        Some(PageRefresh::EveryPage)
    );
    app.dispatch_gesture_binding(Binding::SetPageRefresh(PageRefresh::EverySixPages), None)
        .unwrap();
    assert_eq!(app.controls.page_refresh, PageRefresh::EverySixPages);
    assert_eq!(app.controls.night_page_refresh, None);
}

#[test]
fn history_search_filters_recent_books_and_returns_to_the_list() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::SearchHistory, None)
        .unwrap();
    assert_eq!(app.screen, Screen::LibraryFind);
    // Back leaves the editor for the recent list, not the whole library.
    app.input(Input::PageBack);
    assert_eq!(app.screen, Screen::BookList);
    let books = |app: &Reader| {
        app.items()
            .iter()
            .filter(|item| matches!(item.action, Action::OpenTracked(_)))
            .count()
    };
    assert_eq!(books(&app), 1);
    app.book_list_query = "field notes".into();
    assert_eq!(books(&app), 1);
    capture_test_screen(
        &app,
        &[
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ],
        "READER_HISTORY_SEARCH_SCREENSHOT",
        false,
    );
    app.book_list_query = "nothing like this".into();
    assert_eq!(books(&app), 0);
    assert!(
        app.items()
            .iter()
            .any(|item| matches!(item.action, Action::ClearBookListSearch))
    );
    app.activate(Action::ClearBookListSearch).unwrap();
    assert_eq!(books(&app), 1);
}

#[test]
fn library_menu_bindings_open_their_screens() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    for (binding, screen) in [
        (Binding::OpenCollections, Screen::OrganizeLibrary),
        (Binding::OpenGestureOverview, Screen::GestureOverview),
        (Binding::OpenDocuments, Screen::Library),
    ] {
        app.open_path(&fixture.book).unwrap();
        app.dispatch_gesture_binding(binding, None).unwrap();
        assert_eq!(app.screen, screen, "{binding:?}");
    }
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::OpenBookmarkBrowser, None)
        .unwrap();
    assert_ne!(app.screen, Screen::Book);
}

#[test]
fn statistics_bindings_switch_recording_and_open_reports_like_koreader() {
    use crate::app::reading_history::Page;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let enabled = app.reading_history.options().enabled;
    app.dispatch_gesture_binding(Binding::ToggleStatistics, None)
        .unwrap();
    assert_eq!(app.reading_history.options().enabled, !enabled);
    // KOReader stays on the page and says what changed.
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(
        app.notice.as_deref(),
        Some(if enabled {
            "Statistics disabled"
        } else {
            "Statistics enabled"
        })
    );
    app.dispatch_gesture_binding(Binding::SetStatistics(true), None)
        .unwrap();
    assert!(app.reading_history.options().enabled);
    assert_eq!(app.screen, Screen::Book);
    for (binding, page) in [
        (Binding::StatisticsProgress, Page::Progress),
        (Binding::StatisticsTimeRange, Page::TimeRange),
        (Binding::StatisticsCalendar, Page::Calendar),
    ] {
        app.open_path(&fixture.book).unwrap();
        app.dispatch_gesture_binding(binding, None).unwrap();
        assert_eq!(app.screen, Screen::ReadingHistory(page), "{binding:?}");
    }
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::BookStatistics, None)
        .unwrap();
    assert!(matches!(app.screen, Screen::ReadingHistory(_)));
}

#[test]
fn transfer_book_css_dewatermark_and_crop_bindings_check_their_document() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    // Fixed-page tools are unavailable in a reflowable book.
    for binding in [Binding::SetDewatermark(true), Binding::CropPage] {
        assert!(app.dispatch_gesture_binding(binding, None).is_some());
        assert_eq!(app.screen, Screen::Book, "{binding:?}");
    }
    // Book CSS can only be toggled once the book has some.
    app.dispatch_gesture_binding(Binding::ToggleBookCss, None)
        .unwrap();
    assert_eq!(app.screen, Screen::Book);
    app.dispatch_gesture_binding(Binding::ExportAnnotationTransfer, None)
        .unwrap();
    assert!(app.notice.is_some());
}

#[test]
fn tile_zoom_count_bindings_set_the_column_or_row_count() {
    use crate::library::FixedTileAxis;
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    assert!(
        app.dispatch_gesture_binding(Binding::SetTileZoom(FixedTileAxis::Columns, 30), None)
            .is_some()
    );
    assert_eq!(app.screen, Screen::Book);

    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Tile zoom count.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    assert!(app.fixed.as_ref().unwrap().reading.supports_tile_zoom());
    app.dispatch_gesture_binding(Binding::SetTileZoom(FixedTileAxis::Columns, 30), None)
        .unwrap();
    assert_eq!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .tile_zoom_count_tenths(FixedTileAxis::Columns),
        30
    );
}

#[test]
fn pan_order_bindings_toggle_the_tile_reading_order() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Pan order.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    let prefs = |app: &Reader| app.fixed.as_ref().unwrap().reading.preferences();
    let vertical = prefs(&app).zoom_direction_vertical();
    let bottom = prefs(&app).zoom_bottom_to_top();
    app.dispatch_gesture_binding(Binding::TogglePanVerticalFirst, None)
        .unwrap();
    assert_eq!(prefs(&app).zoom_direction_vertical(), !vertical);
    app.dispatch_gesture_binding(Binding::TogglePanBottomToTop, None)
        .unwrap();
    assert_eq!(prefs(&app).zoom_bottom_to_top(), !bottom);
}

#[test]
fn scan_reflow_bindings_change_text_size_and_scan_only_layout() {
    use crate::library::FixedReflowColumns;
    let fixture = Fixture::new();
    let source = fixture.root.join("Harbor scan.pdf");
    fs::copy(crate::test_fixture("scan-reflow/raster.pdf"), &source).unwrap();
    let mut app = fixture.app();
    app.open_path(&source).unwrap();
    app.activate(Action::FixedPage(1)).unwrap();
    let ocr = crate::ocr::parse_tsv(
        include_bytes!("../../../tests/fixtures/scan-reflow/page-2-ocr.tsv"),
        1350,
        1800,
    )
    .unwrap();
    app.fixed
        .as_mut()
        .unwrap()
        .reading
        .remember_ocr(1, "eng", ocr.text)
        .unwrap();
    app.activate(Action::ReflowScan).unwrap();
    assert!(app.text_flow.as_ref().unwrap().is_scan());
    capture_test_screen(
        &app,
        &[
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ],
        "READER_SCAN_REFLOW_DEFAULTS_SCREENSHOT",
        false,
    );
    let saved = |app: &Reader| {
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .fixed_reflow_text_scale
    };
    let before = app.text_flow.as_ref().unwrap().preferences().text_scale;
    assert_eq!(
        app.dispatch_gesture_binding(Binding::ReflowTextSmaller, None),
        Some(Change::Full)
    );
    let smaller = app.text_flow.as_ref().unwrap().preferences().text_scale;
    assert!(smaller.unwrap() < before.unwrap_or(u16::MAX));
    assert_eq!(saved(&app), smaller);
    app.dispatch_gesture_binding(Binding::ReflowTextLarger, None)
        .unwrap();
    assert!(app.text_flow.as_ref().unwrap().preferences().text_scale > smaller);
    // Scan-only layout choices apply on a reflowed scan.
    app.dispatch_gesture_binding(Binding::SetReflowColumns(FixedReflowColumns::One), None)
        .unwrap();
    assert_eq!(
        app.text_flow.as_ref().unwrap().preferences().columns,
        FixedReflowColumns::One
    );
}

#[test]
fn zoom_factor_bindings_set_the_factor_directly() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Zoom factor binding.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    app.dispatch_gesture_binding(Binding::SetZoomFactor(300), None)
        .unwrap();
    assert_eq!(
        app.fixed.as_ref().unwrap().reading.zoom_factor_hundredths(),
        300
    );
}

#[test]
fn text_recognition_uses_the_books_saved_language_without_asking() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.ocr_assets = Some(crate::ocr_job::test_assets(&fixture.root, &["eng", "deu"]));
    let pdf = fixture.root.join("Recognition language.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    // No language chosen yet: the picker asks.
    app.activate(Action::RecognizeText).unwrap();
    assert_eq!(app.screen, Screen::OcrLanguage);
    app.show(Screen::Fixed);
    // Once the book has a language, recognition uses it at once.
    app.fixed.as_mut().unwrap().reading.ocr_language = Some("deu".into());
    app.activate(Action::RecognizeText).unwrap();
    assert_ne!(app.screen, Screen::OcrLanguage);
    assert!(app.ocr.is_some());
    // The scan tools offer changing it.
    app.ocr = None;
    assert!(
        app.scan_items()
            .iter()
            .any(|item| item.title == "Recognition language"
                && matches!(item.action, Action::Show(Screen::OcrLanguage)))
    );
}

#[test]
fn settings_show_the_installed_reader_version() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let version = app
        .reading_settings_items()
        .into_iter()
        .find(|item| item.title == "Reader version")
        .expect("Settings list the Reader version");
    assert_eq!(
        version.detail.as_deref(),
        Some(concat!("PrimitiveOS Reader ", env!("CARGO_PKG_VERSION")))
    );
}

#[test]
fn background_cleanup_setting_is_saved_and_reaches_the_pdf() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    let pdf = fixture.root.join("Background cleanup.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    assert!(
        !app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .background_cleanup
    );
    app.activate(Action::BackgroundCleanup(true)).unwrap();
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .background_cleanup
    );
    // Reopening keeps the book's choice.
    app.open_path(&fixture.book).unwrap();
    app.open_path(&pdf).unwrap();
    assert!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .background_cleanup
    );
    // A reflowable book cannot use it.
    app.open_path(&fixture.book).unwrap();
    assert!(app.activate(Action::BackgroundCleanup(true)).is_err());
}

#[test]
fn navigation_menu_toggles_bookmark_browsing() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let row = |app: &Reader| {
        app.navigation_items()
            .into_iter()
            .find(|item| item.title == "Bookmark browsing")
            .expect("Navigation lists Bookmark browsing")
    };
    assert_eq!(row(&app).detail.as_deref(), Some("Off"));
    app.activate(row(&app).action).unwrap();
    assert!(app.bookmark_flipping_active());
    assert_eq!(
        row(&app).detail.as_deref(),
        Some("On · turn pages between bookmarks")
    );
    app.activate(row(&app).action).unwrap();
    assert!(!app.bookmark_flipping_active());
}

#[test]
fn custom_contents_can_be_cleared_after_a_second_tap() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let id = app.open_book_id().unwrap();
    let here = app.current_position().unwrap();
    let mut later = here.clone();
    later.chapter += 1;
    later.anchor = None;
    {
        let chapters = &mut app.library.state_mut(id).unwrap().custom_contents;
        chapters.save(here, "Opening").unwrap();
        chapters.save(later, "Second").unwrap();
    }
    let count = |app: &Reader| {
        app.library
            .state(id)
            .unwrap()
            .custom_contents
            .entries()
            .len()
    };
    assert_eq!(count(&app), 2);
    app.show(Screen::CustomContents);
    let clear = |app: &Reader| {
        app.items()
            .into_iter()
            .find(|item| item.title == "Clear custom contents")
            .expect("Custom contents offers Clear")
    };
    app.activate(clear(&app).action).unwrap();
    assert_eq!(count(&app), 2, "the first tap only asks");
    assert_eq!(
        clear(&app).detail.as_deref(),
        Some("Tap again to remove all 2 chapters")
    );
    // Leaving the screen cancels the question.
    app.show(Screen::Book);
    app.show(Screen::CustomContents);
    assert_eq!(
        clear(&app).detail.as_deref(),
        Some("Remove every custom chapter")
    );
    app.activate(clear(&app).action).unwrap();
    app.activate(clear(&app).action).unwrap();
    assert_eq!(count(&app), 0);
}

#[test]
fn touch_unlock_and_toggle_bindings_restore_page_touch() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::ToggleTouch, None)
        .unwrap();
    assert!(app.touch_locked);
    app.dispatch_gesture_binding(Binding::ToggleTouch, None)
        .unwrap();
    assert!(!app.touch_locked);
    app.dispatch_gesture_binding(Binding::LockTouch, None)
        .unwrap();
    assert_eq!(
        app.dispatch_gesture_binding(Binding::UnlockTouch, None),
        Some(Change::Partial)
    );
    assert!(!app.touch_locked);
    // Unlocking an unlocked page changes nothing.
    assert_eq!(
        app.dispatch_gesture_binding(Binding::UnlockTouch, None),
        Some(Change::None)
    );
}

#[test]
fn recognition_language_binding_opens_the_picker() {
    let fixture = Fixture::new();
    let mut app = canvas_reader(&fixture);
    app.open_path(&fixture.book).unwrap();
    app.dispatch_gesture_binding(Binding::ChooseOcrLanguage, None)
        .unwrap();
    assert_ne!(app.screen, Screen::OcrLanguage, "not in a reflowable book");
    app.ocr_assets = Some(crate::ocr_job::test_assets(&fixture.root, &["eng", "deu"]));
    let pdf = fixture.root.join("Recognition picker.pdf");
    fs::write(&pdf, crate::fixed::tests::document()).unwrap();
    app.open_path(&pdf).unwrap();
    app.dispatch_gesture_binding(Binding::ChooseOcrLanguage, None)
        .unwrap();
    assert_eq!(app.screen, Screen::OcrLanguage);
}

#[test]
fn a_gesture_runs_a_saved_profile_by_name_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    app.save_reading_profile("Evening").unwrap();
    let id = crate::reading_profiles::binding_id("Evening");
    app.show(Screen::GestureBinding(Gesture::TapTopLeft));
    assert!(app.items().iter().any(|item| {
        item.title == "Profile: Evening"
            && matches!(
                item.action,
                Action::BindGesture(Gesture::TapTopLeft, Binding::ApplyProfile(bound)) if bound == id
            )
    }));
    app.show(Screen::Book);
    assert!(
        app.dispatch_gesture_binding(Binding::ApplyProfile(id), None)
            .is_some()
    );
    assert_ne!(
        app.notice.as_deref(),
        Some("That profile is no longer saved")
    );
    app.dispatch_gesture_binding(Binding::ApplyProfile(id ^ 1), None);
    assert_eq!(
        app.notice.as_deref(),
        Some("That profile is no longer saved")
    );
}

#[test]
fn toggle_and_cycle_gestures_say_what_they_chose_like_koreader() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let shown = |app: &Reader| app.notifications.visible_message().map(str::to_owned);
    app.dispatch_gesture_binding(Binding::CycleHighlightAction, None)
        .unwrap();
    let message = shown(&app).unwrap_or_default();
    assert!(
        message.starts_with("Default highlight action: "),
        "{message}"
    );
    app.dispatch_gesture_binding(Binding::ToggleLinks, None)
        .unwrap();
    let message = shown(&app).unwrap_or_default();
    assert!(message.starts_with("Tap to follow links: "), "{message}");
    app.dispatch_gesture_binding(Binding::IncreaseFont, None)
        .unwrap();
    let message = shown(&app).unwrap_or_default();
    assert!(message.starts_with("Font size: "), "{message}");
    app.dispatch_gesture_binding(Binding::ToggleReadingOrder, None)
        .unwrap();
    assert_eq!(shown(&app).as_deref(), Some("Right-to-left page turning"));
    app.dispatch_gesture_binding(Binding::TogglePageScroll, None)
        .unwrap();
    assert_eq!(shown(&app).as_deref(), Some("View mode: continuous"));
    app.dispatch_gesture_binding(Binding::CycleHighlightStyle, None)
        .unwrap();
    let message = shown(&app).unwrap_or_default();
    assert!(message.starts_with("Default highlight style: "), "{message}");
}
