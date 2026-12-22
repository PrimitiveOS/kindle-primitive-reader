use super::*;
use crate::app::tests::{Fixture, capture_test_screen};
use crate::fixed_session::tests::striped_pdf_sized_bytes;
use primitive_app::{App, frame};

fn screen_tap(app: &mut Reader, area: Rect) -> Change {
    app.input(Input::Tap(
        (area.x + area.w / 2) as f32,
        (area.y + area.h / 2) as f32,
    ))
}

#[test]
fn text_profiles_can_add_edit_and_run_an_exact_line_spacing_dispatcher_action() {
    let fixture = Fixture::new();
    let mut app = fixture.app();
    app.open_path(&fixture.book).unwrap();
    let profile = app.capture_profile("Line spacing action").unwrap();
    app.commit_profiles(vec![profile]).unwrap();

    let add_field = NumberField::ProfileLineSpacing(0, None);
    app.show(Screen::ReadingProfileActions(0));
    assert!(app.items().iter().any(|item| {
        item.title == "Set line spacing…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == add_field)
    }));
    app.show(Screen::NumberingValue(add_field));
    app.editor.text = "127".chars().collect();
    app.apply_numbering_input(add_field).unwrap();
    assert_eq!(
        app.profiles[0].actions(),
        &[crate::app::gestures::Binding::SetLineSpacing(127)]
    );

    app.show(Screen::ReadingProfileActions(0));
    let edit_field = NumberField::ProfileLineSpacing(0, Some(0));
    assert!(app.items().iter().any(|item| {
        item.title == "Change line spacing · 127%…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == edit_field)
    }));
    app.show(Screen::NumberingValue(edit_field));
    app.editor.text = "145".chars().collect();
    app.apply_numbering_input(edit_field).unwrap();
    assert_eq!(
        app.profiles[0].actions(),
        &[crate::app::gestures::Binding::SetLineSpacing(145)]
    );

    app.show(Screen::ReadingProfileActions(0));
    let add_font_field = NumberField::ProfileFontSize(0, None);
    assert!(app.items().iter().any(|item| {
        item.title == "Set font size…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == add_font_field)
    }));
    app.show(Screen::NumberingValue(add_font_field));
    app.editor.text = "18.5".chars().collect();
    app.apply_numbering_input(add_font_field).unwrap();
    assert!(
        app.profiles[0]
            .actions()
            .contains(&crate::app::gestures::Binding::SetFontSize(185))
    );

    app.show(Screen::ReadingProfileActions(0));
    let edit_font_field = NumberField::ProfileFontSize(0, Some(1));
    assert!(app.items().iter().any(|item| {
        item.title == "Change font size · 18.5…"
            && matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == edit_font_field)
    }));
    app.show(Screen::NumberingValue(edit_font_field));
    app.editor.text = "19.4".chars().collect();
    app.apply_numbering_input(edit_font_field).unwrap();
    assert!(
        app.profiles[0]
            .actions()
            .contains(&crate::app::gestures::Binding::SetFontSize(194))
    );

    app.open_path(&fixture.book).unwrap();
    app.apply_reading_profile(0).unwrap();
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .effective_line_spacing_percent(),
        145
    );
    assert_eq!(
        app.active
            .as_ref()
            .unwrap()
            .reading
            .config
            .settings
            .logical_font_size,
        Some(19.4)
    );
}

fn row(app: &mut Reader, title: &str) -> Change {
    // Page to the row first; longer lists put later rows on another page.
    let offset = crate::app::tests::show_list_item(app, title);
    let row = app.list_geometry().row(offset);
    app.input(Input::Tap(116.0, (row.y + row.h / 2) as f32))
}

fn name_from_keyboard(app: &mut Reader, name: &str) {
    app.editor.text = name.chars().collect();
    app.editor.caret = app.editor.text.len();
    let layout = Layout::new(WIDTH, HEIGHT, 4, 5);
    let activation = (945..HEIGHT)
        .step_by(8)
        .find_map(|y| {
            (850..WIDTH).step_by(8).find_map(|x| {
                let key = keyboard_key(&layout, &app.editor, "Save", x as f32, y as f32)?;
                let mut editor = Editor::new(48);
                matches!(editor.press(key), Press::Go).then_some((x as f32, y as f32))
            })
        })
        .unwrap();
    assert_eq!(
        app.input(Input::Tap(activation.0, activation.1)),
        Change::Partial
    );
}

fn specimen(fixture: &Fixture, name: &str, width: u32, height: u32) -> PathBuf {
    let path = fixture.root.join(name);
    fs::write(&path, striped_pdf_sized_bytes(3, width, height)).unwrap();
    path
}

fn confirm(app: &mut Reader, action: Confirm, choice: SheetAction) -> Change {
    let button = profile_confirmation_sheet(app.navigation_layout(), "", action).button(choice);
    screen_tap(app, button)
}

#[test]
fn reading_profiles_save_pdf_and_text_share_management_and_restore_compatible_book_settings() {
    let f = Fixture::new();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let pdf = specimen(&f, "Scanned journal.pdf", 612, 820);
    let other = specimen(&f, "Wide scan.pdf", 820, 612);
    let mut app = Reader::open(&f.root, &f.state, fonts.clone()).unwrap();
    app.open_path(&f.book).unwrap();
    app.show(Screen::ReadingProfiles);
    assert_eq!(row(&mut app, "Save current settings"), Change::Partial);
    name_from_keyboard(&mut app, "Text at dusk");
    assert_eq!(app.screen, Screen::ReadingProfiles);
    app.open_path(&pdf).unwrap();
    assert!(
        app.top_config_items(TopGroup::Appearance)
            .iter()
            .any(|item| { matches!(item.action, Action::Show(Screen::ReadingProfiles)) })
    );
    app.activate(Action::ScanGamma(20)).unwrap();
    app.activate(Action::SetFixedRotation(1)).unwrap();
    app.activate(Action::SetFixedTileZoom(FixedTileAxis::Rows, 24))
        .unwrap();
    let source_view = app.fixed.as_ref().unwrap().reading.preferences();
    app.show(Screen::ReadingProfiles);
    assert_eq!(row(&mut app, "Save current settings"), Change::Partial);
    name_from_keyboard(&mut app, "Large scans");
    assert_eq!(app.screen, Screen::ReadingProfiles);
    capture_test_screen(&app, &fonts, "READER_PROFILES_LIST", false);
    assert_eq!(row(&mut app, "Text at dusk"), Change::Partial);
    assert_eq!(row(&mut app, "Apply to this book"), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingProfile(0));
    assert!(
        app.items().iter().any(
            |item| item.title == "Apply to this book" && matches!(item.action, Action::Heading)
        )
    );
    assert!(app.activate(Action::ApplyProfile(0)).is_err());
    assert!(app.activate(Action::UpdateReadingProfile(0)).is_err());
    assert_eq!(
        screen_tap(&mut app, primitive_ui::back_button(WIDTH as i32)),
        Change::Partial
    );
    assert_eq!(row(&mut app, "Large scans"), Change::Partial);
    capture_test_screen(&app, &fonts, "READER_PROFILES_DETAILS", true);
    assert_eq!(row(&mut app, "Rename"), Change::Partial);
    assert_eq!(app.editor.string(), "Large scans");
    assert_eq!(app.input(Input::PageBack), Change::Partial);
    assert_eq!(row(&mut app, "Rename"), Change::Partial);
    name_from_keyboard(&mut app, "Scanned journals");
    assert_eq!(app.profiles[1].name(), "Scanned journals");
    assert_eq!(row(&mut app, "Duplicate"), Change::Partial);
    name_from_keyboard(&mut app, "Evening scans");
    assert_eq!(app.profiles.len(), 3);
    assert_eq!(row(&mut app, "Evening scans"), Change::Partial);
    assert_eq!(row(&mut app, "Delete"), Change::Partial);
    capture_test_screen(&app, &fonts, "READER_PROFILES_CONFIRM", false);
    assert_eq!(
        confirm(&mut app, Confirm::Delete, SheetAction::Cancel),
        Change::Partial
    );
    assert_eq!(app.profiles.len(), 3);
    assert_eq!(row(&mut app, "Delete"), Change::Partial);
    assert_eq!(
        confirm(&mut app, Confirm::Delete, SheetAction::Confirm),
        Change::Partial
    );
    assert_eq!(app.profiles.len(), 2);
    assert_eq!(row(&mut app, "Scanned journals"), Change::Partial);
    assert_eq!(
        row(&mut app, "Replace with current settings"),
        Change::Partial
    );
    assert_eq!(
        confirm(&mut app, Confirm::Replace, SheetAction::Cancel),
        Change::Partial
    );

    let old_defaults = app.document_defaults.templates.clone();
    let old_controls = app.controls;
    app.open_path(&other).unwrap();
    app.fixed.as_mut().unwrap().reading.jump(1).unwrap();
    let target = app.fixed.as_mut().unwrap();
    let crop = crate::fixed_text::PdfTextRect {
        x0: 0.12,
        y0: 0.10,
        x1: 0.89,
        y1: 0.90,
    };
    target
        .reading
        .restore_view(FixedPreferences {
            crop: Some(crop),
            force_ocr: true,
            // A hand-set crop applies to a page-width view; content zoom trims itself.
            content_fit: None,
            zoom_fit_axis: None,
            width_fit: true,
            ..target.reading.preferences()
        })
        .unwrap();
    app.activate(Action::ToggleBookmark).unwrap();
    let target = app.fixed.as_ref().unwrap();
    let id = target.id;
    let position = fixed_position(&target.reading);
    let marks = app.library.state(id).unwrap().bookmarks.clone();
    app.show(Screen::ReadingProfile(1));
    assert_eq!(row(&mut app, "Apply to this book"), Change::Partial);
    assert_eq!(app.screen, Screen::Fixed);
    let target = app.fixed.as_ref().unwrap();
    let applied = target.reading.preferences();
    assert_eq!(fixed_position(&target.reading), position);
    assert_eq!(target.reading.preferences().crop, Some(crop));
    assert!(applied.force_ocr);
    assert_eq!(applied.turns, 1);
    assert_eq!(applied.scan_gamma_tenths, Some(20));
    let tile = applied.tile_zoom.unwrap();
    assert_eq!(tile.axis, FixedTileAxis::Rows);
    assert_eq!(tile.count_tenths, 24);
    assert_ne!(
        tile.width_factor,
        source_view.tile_zoom.unwrap().width_factor
    );
    assert_eq!(app.library.state(id).unwrap().bookmarks, marks);
    assert_eq!(app.document_defaults.templates, old_defaults);
    assert_eq!(
        serde_json::to_value(app.controls).unwrap(),
        serde_json::to_value(old_controls).unwrap()
    );

    app.activate(Action::FitPage(false)).unwrap();
    app.show(Screen::ReadingProfile(1));
    assert_eq!(
        row(&mut app, "Replace with current settings"),
        Change::Partial
    );
    assert_eq!(
        confirm(&mut app, Confirm::Replace, SheetAction::Confirm),
        Change::Partial
    );
    let bytes = app.reading_backup_bytes().unwrap();
    let mut reopened = Reader::open(&f.root, &f.state, fonts).unwrap();
    assert_eq!(reopened.profiles, app.profiles);
    assert!(reopened.prepare_reading_backup(&bytes).is_ok());
    reopened.open_path(&other).unwrap();
    assert_eq!(
        fixed_position(&reopened.fixed.as_ref().unwrap().reading),
        position
    );
    assert!(
        reopened
            .fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .tile_zoom
            .is_none()
    );
    assert!(reopened.activate(Action::ApplyProfile(0)).is_err());
}

#[test]
fn profile_action_editor_saves_order_and_executes_actions_after_settings() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    let before = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_size;
    let mut profile = app.capture_profile("Action order").unwrap();
    profile
        .set_actions(vec![Binding::IncreaseFont, Binding::DecreaseFont])
        .unwrap();
    app.commit_profiles(vec![profile]).unwrap();

    app.show(Screen::ReadingProfileActions(0));
    // Selected actions are listed in run order and numbered.
    assert!(
        app.items()
            .iter()
            .any(|item| item.title == "1. Increase font size")
    );
    app.activate(Action::MoveProfileAction(0, 1, 0)).unwrap();
    assert_eq!(
        app.profiles[0].actions(),
        [Binding::DecreaseFont, Binding::IncreaseFont]
    );
    app.activate(Action::ToggleProfileAction(0, Binding::DecreaseFont))
        .unwrap();
    app.apply_reading_profile(0).unwrap();
    let after = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_size;
    assert!(after > before);
}

#[test]
fn profile_quick_menu_runs_one_action_or_applies_the_full_profile() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    app.open_path(&fixture.book).unwrap();
    let mut profile = app.capture_profile("Quick menu").unwrap();
    profile
        .set_actions(vec![Binding::IncreaseFont, Binding::DecreaseFont])
        .unwrap();
    app.commit_profiles(vec![profile]).unwrap();
    let saved_font_size = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_size;

    app.activate(Action::ShowProfileQuickMenu(0)).unwrap();
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(
        app.multiswipe_menu.as_ref().unwrap().profile_index(),
        Some(0)
    );
    assert_eq!(app.input(Input::Tap(300.0, 350.0)), Change::Partial);
    let after_one = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_size;
    assert!(after_one > saved_font_size);
    assert!(app.multiswipe_menu.is_none());

    app.activate(Action::ShowProfileQuickMenu(0)).unwrap();
    assert_eq!(app.input(Input::Tap(632.0, 1392.0)), Change::Partial);
    let after_profile = app
        .active
        .as_ref()
        .unwrap()
        .reading
        .config
        .settings
        .font_size;
    assert_eq!(after_profile, saved_font_size);
    assert!(app.multiswipe_menu.is_none());
}

#[test]
fn profile_action_editor_offers_dynamic_targets_and_keeps_their_ids() {
    let fixture = Fixture::new();
    let fonts = vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")];
    let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    app.open_path(&fixture.book).unwrap();
    let profile = app.capture_profile("Dynamic actions").unwrap();
    app.commit_profiles(vec![profile]).unwrap();

    fs::create_dir_all(&app.fonts_directory).unwrap();
    fs::copy(
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        app.fonts_directory.join("ProfileFont.ttf"),
    )
    .unwrap();
    app.available_fonts = crate::reading_fonts::available(&app.fonts_directory).unwrap();
    app.book_shortcut_command(book_shortcuts::Command::Add(
        book_shortcuts::Kind::Book,
        PathBuf::from("Field Notes.epub"),
    ))
    .unwrap();
    let mut presets = app.footer_presets.clone();
    crate::app::footer_presets::insert(
        &mut presets,
        "Evening",
        app.controls,
        None,
        app.footer_custom_text.clone(),
    )
    .unwrap();
    crate::app::footer_presets::save(&app.footer_presets_path, &presets).unwrap();
    app.footer_presets = presets;

    let font = Binding::SetReadingFont(crate::reading_fonts::dispatcher_binding_id(
        "ProfileFont.ttf",
    ));
    let typography_language =
        Binding::SetTypographyLanguage(crate::typography_language::dispatcher_binding_id("fr"));
    let shortcut = Binding::BookShortcut(1);
    let footer = Binding::FooterPreset(app.footer_presets[0].id);
    let highlight =
        Binding::SetHighlightAction(crate::reading_controls::SelectionLongPressAction::Select);
    let overlap = Binding::SetPageOverlapStyle(crate::PageOverlapStyle::DashedLine);
    let font_weight = Binding::SetFontWeight(2);
    let font_contrast = Binding::SetFontContrast(43);
    let font_hinting = Binding::SetFontHinting(crate::FontHinting::Native);
    let font_kerning = Binding::SetFontKerning(crate::FontKerningMode::Good);
    let visible_pages = Binding::SetVisiblePages(2);
    let book_tweak_editor = Binding::EditBookTweak;
    let horizontal_margin = Binding::SetHorizontalMargins(4);
    let vertical_margin_sync = Binding::SetVerticalMarginsLinked(true);
    let publisher_css = Binding::SetPublisherStyles(false);
    let embedded_fonts = Binding::SetEmbeddedFonts(false);
    let content_dpi = Binding::SetRenderDpi(167);
    let image_scaling = Binding::SetSmoothImages(true);
    let night_images = Binding::SetNightImagesInverted(false);
    let continuous = Binding::SetPageScroll(true);
    let top_header = Binding::SetTopStatusHeader(true);
    let publisher_render_mode = Binding::SetPublisherRenderMode(crate::PublisherRenderMode::Web);
    let tweak = Binding::StyleTweak(crate::app::gestures::TweakId::new(
        &crate::user_styles::PRESETS[0],
    ));
    let items = app.profile_action_items(0);
    assert!(!items.iter().any(|item| matches!(
        &item.action,
        Action::ToggleProfileAction(
            0,
            Binding::SetForceOcr(_)
                | Binding::SetScanStraighten(_)
                | Binding::SetZoomOverlapHorizontal(_)
                | Binding::SetZoomOverlapVertical(_)
        )
    )));
    for (title, expected) in [
        ("Set font: ProfileFont.ttf", font),
        ("Set typography language: French", typography_language),
        ("Open Field Notes.epub", shortcut),
        ("Apply status bar: Evening", footer),
        ("Highlight action: Select and highlight", highlight),
        ("Page overlap: Dashed line", overlap),
        ("Set font weight: +1", font_weight),
        ("Set font contrast: 4.00", font_contrast),
        ("Set font hinting: Native", font_hinting),
        ("Set font kerning: Good", font_kerning),
        ("Set two columns", visible_pages),
        ("Edit book-specific style tweak", book_tweak_editor),
        ("Set L/R margins: 30", horizontal_margin),
        ("Set top/bottom margin sync: On", vertical_margin_sync),
        ("Set publisher CSS: Off", publisher_css),
        ("Set embedded fonts: Off", embedded_fonts),
        ("Set content DPI: 167", content_dpi),
        ("Set image scaling: Best", image_scaling),
        ("Set night images: Original", night_images),
        ("Set page mode: Continuous", continuous),
        ("Set top status header: On", top_header),
        ("Set render mode: Web", publisher_render_mode),
        (crate::user_styles::PRESETS[0].title, tweak),
    ] {
        assert!(items.iter().any(|item| {
            item.title == title
                && matches!(&item.action, Action::ToggleProfileAction(0, action) if *action == expected)
        }));
        app.toggle_profile_action(0, expected).unwrap();
    }

    let reopened = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
    for expected in [
        font,
        typography_language,
        shortcut,
        footer,
        highlight,
        overlap,
        font_weight,
        font_contrast,
        font_hinting,
        font_kerning,
        visible_pages,
        book_tweak_editor,
        horizontal_margin,
        vertical_margin_sync,
        publisher_css,
        embedded_fonts,
        content_dpi,
        image_scaling,
        night_images,
        continuous,
        top_header,
        publisher_render_mode,
        tweak,
    ] {
        assert!(reopened.profiles[0].actions().contains(&expected));
    }

    let pdf = specimen(&fixture, "Fixed profile actions.pdf", 612, 820);
    let mut fixed_app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
    fixed_app.open_path(&pdf).unwrap();
    let fixed_profile = fixed_app.capture_profile("Fixed actions").unwrap();
    fixed_app.commit_profiles(vec![fixed_profile]).unwrap();
    let fixed_items = fixed_app.profile_action_items(0);
    for expected in [
        Binding::SetForceOcr(false),
        Binding::SetForceOcr(true),
        Binding::SetScanStraighten(0),
        Binding::SetScanStraighten(5),
        Binding::SetScanStraighten(10),
        Binding::SetScanStraighten(15),
        Binding::SetScanStraighten(25),
        Binding::SetZoomOverlapHorizontal(0),
        Binding::SetZoomOverlapHorizontal(12),
        Binding::SetZoomOverlapHorizontal(24),
        Binding::SetZoomOverlapHorizontal(36),
        Binding::SetZoomOverlapHorizontal(48),
        Binding::SetZoomOverlapHorizontal(60),
        Binding::SetZoomOverlapHorizontal(72),
        Binding::SetZoomOverlapHorizontal(84),
        Binding::SetZoomOverlapVertical(0),
        Binding::SetZoomOverlapVertical(12),
        Binding::SetZoomOverlapVertical(24),
        Binding::SetZoomOverlapVertical(36),
        Binding::SetZoomOverlapVertical(48),
        Binding::SetZoomOverlapVertical(60),
        Binding::SetZoomOverlapVertical(72),
        Binding::SetZoomOverlapVertical(84),
    ] {
        assert!(fixed_items.iter().any(|item| {
            matches!(&item.action, Action::ToggleProfileAction(0, action) if *action == expected)
        }));
    }
    let horizontal_overlap = Binding::SetZoomOverlapHorizontal(48);
    fixed_app
        .toggle_profile_action(0, horizontal_overlap)
        .unwrap();
    let action_position = fixed_app.profiles[0]
        .actions()
        .iter()
        .position(|action| *action == horizontal_overlap)
        .unwrap();
    let overlap_editor = super::super::NumberField::ProfileZoomOverlap(
        0,
        Some(action_position),
        super::super::ZoomOverlapAxis::Horizontal,
    );
    assert!(
        fixed_app
            .profile_action_items(0)
            .iter()
            .any(|item| { matches!(&item.action, Action::Show(Screen::NumberingValue(value)) if *value == overlap_editor) })
    );
    fixed_app.show(Screen::NumberingValue(overlap_editor));
    fixed_app.editor.text = "61".chars().collect();
    fixed_app.apply_numbering_input(overlap_editor).unwrap();
    assert!(
        fixed_app.profiles[0]
            .actions()
            .contains(&Binding::SetZoomOverlapHorizontal(61))
    );
    assert!(!fixed_items.iter().any(|item| {
        matches!(
            &item.action,
            Action::ToggleProfileAction(0, action)
                if matches!(
                    *action,
                    Binding::SetFontWeight(_)
                        | Binding::SetFontContrast(_)
                        | Binding::SetFontHinting(_)
                        | Binding::SetFontKerning(_)
                        | Binding::EditBookTweak
                        | Binding::SetVisiblePages(_)
                        | Binding::SetHorizontalMargins(_)
                        | Binding::SetTopMargin(_)
                        | Binding::SetBottomMargin(_)
                        | Binding::SetVerticalMarginsLinked(_)
                        | Binding::SetPublisherStyles(_)
                        | Binding::SetEmbeddedFonts(_)
                        | Binding::SetRenderDpi(_)
                        | Binding::SetSmoothImages(_)
                        | Binding::SetNightImagesInverted(_)
                        | Binding::SetPageScroll(_)
                        | Binding::SetTopStatusHeader(_)
                        | Binding::SetPublisherRenderMode(_)
                )
        )
    }));
}

#[test]
fn reading_profiles_keep_saved_files_frames_and_positions_when_storage_changes() {
    let f = Fixture::new();
    let pdf = specimen(&f, "Scanned journal.pdf", 612, 820);
    let mut app = f.app();
    app.open_path(&pdf).unwrap();
    app.activate(Action::ScanGamma(20)).unwrap();
    app.save_reading_profile("Scans").unwrap();
    let saved = fs::read(&app.profiles_path).unwrap();
    fs::write(&app.profiles_path, b"{broken").unwrap();
    assert!(
        app.edit_reading_profile_name(Name::Rename(0), "New name")
            .is_err()
    );
    assert_eq!(app.profiles[0].name(), "Scans");
    assert_eq!(fs::read(&app.profiles_path).unwrap(), b"{broken");
    fs::write(&app.profiles_path, saved).unwrap();
    app.activate(Action::ScanGamma(10)).unwrap();
    let fixed = app.fixed.as_ref().unwrap();
    let before = fixed.reading.preferences();
    let position = fixed_position(&fixed.reading);
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    let mut canvas = Canvas::new(WIDTH, HEIGHT, &[font.display().to_string()]).unwrap();
    let pixels = frame(&app, &mut canvas, false);
    let source = fs::read(&pdf).unwrap();
    fs::write(&pdf, striped_pdf_sized_bytes(3, 408, 622)).unwrap();
    assert!(app.activate(Action::ApplyProfile(0)).is_err());
    fs::write(&pdf, source).unwrap();
    app.save().unwrap();
    let original = f.root.join("saved-library.json");
    fs::rename(&f.state, &original).unwrap();
    fs::create_dir(&f.state).unwrap();
    assert!(app.activate(Action::ApplyProfile(0)).is_err());
    let fixed = app.fixed.as_ref().unwrap();
    assert_eq!(fixed.reading.preferences(), before);
    assert_eq!(fixed_position(&fixed.reading), position);
    assert_eq!(frame(&app, &mut canvas, false), pixels);
    fs::remove_dir(&f.state).unwrap();
    fs::rename(original, &f.state).unwrap();
    app.activate(Action::ApplyProfile(0)).unwrap();
    assert_eq!(
        app.fixed
            .as_ref()
            .unwrap()
            .reading
            .preferences()
            .scan_gamma_tenths,
        Some(20)
    );
}

#[test]
fn reading_profile_fields_are_drafts_and_apply_only_selected_text_settings() {
    let f = Fixture::new();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let mut app = Reader::open(&f.root, &f.state, fonts.clone()).unwrap();
    app.open_path(&f.book).unwrap();
    let settings = app.active.as_ref().unwrap().reading.config.settings;
    app.activate(Action::Text(Settings {
        font_size: 65.,
        logical_font_size: None,
        margin: 44,
        ..settings
    }))
    .unwrap();
    app.save_reading_profile("Large text").unwrap();
    let legacy = fs::read(&app.profiles_path).unwrap();
    assert!(!String::from_utf8_lossy(&legacy).contains("\"fields\""));
    app.show(Screen::ReadingProfile(0));
    assert_eq!(row(&mut app, "Included settings"), Change::Partial);
    assert_eq!(row(&mut app, "Clear all"), Change::Partial);
    let (save, cancel) = field_buttons(NavigationLayout::PORTRAIT);
    capture_test_screen(&app, &fonts, "READER_PROFILE_FIELDS_TEXT", false);
    assert_eq!(screen_tap(&mut app, cancel), Change::Partial);
    assert_eq!(fs::read(&app.profiles_path).unwrap(), legacy);
    assert_eq!(row(&mut app, "Included settings"), Change::Partial);
    assert_eq!(row(&mut app, "Clear all"), Change::Partial);
    assert_eq!(screen_tap(&mut app, save), Change::Partial);
    assert_eq!(app.screen, Screen::ReadingProfile(0));
    assert!(app.profiles[0].selection().is_empty());
    assert_ne!(fs::read(&app.profiles_path).unwrap(), legacy);
    assert_eq!(row(&mut app, "Included settings"), Change::Partial);
    assert_eq!(row(&mut app, "Font size"), Change::Partial);
    assert_eq!(app.input(Input::PageForward), Change::Partial);
    assert_eq!(screen_tap(&mut app, save), Change::Partial);
    assert_eq!(app.profiles[0].selection(), [Field::FontSize]);
    assert!(app.profile_fields.is_empty());

    let settings = app.active.as_ref().unwrap().reading.config.settings;
    app.activate(Action::Text(Settings {
        font_size: 49.,
        logical_font_size: None,
        margin: 93,
        ..settings
    }))
    .unwrap();
    app.activate(Action::ReadingMode(true)).unwrap();
    let active = app.active.as_ref().unwrap();
    let anchor = active.reading.anchor();
    let id = active.id;
    let mut before = app.library.state(id).unwrap().preferences.clone();
    app.activate(Action::ApplyProfile(0)).unwrap();
    before.font_size = Some(65.);
    assert_eq!(app.library.state(id).unwrap().preferences, before);
    let active = app.active.as_ref().unwrap();
    assert_eq!(active.reading.anchor(), anchor);
    assert!(active.reading.config.scroll);

    let settings = active.reading.config.settings;
    app.activate(Action::Text(Settings {
        font_size: 48.,
        ..settings
    }))
    .unwrap();
    app.activate(Action::UpdateReadingProfile(0)).unwrap();
    let saved = app.profiles[0].text_preferences();
    assert_eq!(saved.font_size, Some(48.));
    assert_eq!(saved.margin, Some(44));
    let bytes = app.reading_backup_bytes().unwrap();
    assert!(app.prepare_reading_backup(&bytes).is_ok());
    let reopened = Reader::open(&f.root, &f.state, fonts).unwrap();
    assert_eq!(reopened.profiles[0].selection(), [Field::FontSize]);
}

#[test]
fn reading_profile_fields_apply_provider_specific_comic_and_djvu_settings() {
    let f = Fixture::new();
    let fonts = vec![
        crate::test_fixture("fonts/NotoSans-Regular.ttf"),
        crate::test_fixture("fonts/NotoSans-Bold.ttf"),
    ];
    let djvu = f.root.join("Beacon atlas.djvu");
    let comic = f.root.join("Signals.cbz");
    fs::copy(crate::test_fixture("beacon-atlas.djvu"), &djvu).unwrap();
    fs::copy(crate::test_fixture("harbor-signals.cbz"), &comic).unwrap();
    let mut app = Reader::open(&f.root, &f.state, fonts.clone()).unwrap();
    app.open_path(&djvu).unwrap();
    app.activate(Action::ScanContrast(true)).unwrap();
    app.save_reading_profile("Atlas contrast").unwrap();
    let original = serde_json::to_value(&app.profiles).unwrap();
    let mut invalid = original.clone();
    // Gamma is valid from SCAN_GAMMA_MIN (8) to SCAN_GAMMA_MAX (500); 501 is out of range.
    invalid[0]["fixed"]["settings"]["scan_gamma_tenths"] = 501.into();
    assert!(reading_profiles::decode(invalid).is_err());
    let mut invalid = original;
    // Facing pages belong to comics and EPUBs, not DjVu.
    invalid[0]["fields"] = serde_json::json!(["scan_contrast", "spreads"]);
    assert!(reading_profiles::decode(invalid).is_err());
    app.edit_profile_fields(0).unwrap();
    app.set_profile_fields(false).unwrap();
    app.toggle_profile_field(Field::ScanContrast).unwrap();
    assert!(app.toggle_profile_field(Field::Spreads).is_err());
    capture_test_screen(&app, &fonts, "READER_PROFILE_FIELDS_DJVU", true);
    assert_eq!(
        screen_tap(&mut app, field_buttons(NavigationLayout::PORTRAIT).0),
        Change::Partial
    );
    app.activate(Action::ScanContrast(false)).unwrap();
    app.activate(Action::SetFixedTileZoom(FixedTileAxis::Columns, 21))
        .unwrap();
    let current = app.fixed.as_ref().unwrap();
    let page = current.reading.page();
    let mut before = current.reading.preferences();
    app.activate(Action::ApplyProfile(0)).unwrap();
    before.scan_contrast = true;
    let current = app.fixed.as_ref().unwrap();
    assert_eq!(current.reading.page(), page);
    assert_eq!(current.reading.preferences(), before);

    app.open_path(&comic).unwrap();
    assert!(app.activate(Action::ApplyProfile(0)).is_err());
    app.activate(Action::ReversePageDirection).unwrap();
    app.save_reading_profile("Comic direction").unwrap();
    app.edit_profile_fields(1).unwrap();
    app.set_profile_fields(false).unwrap();
    app.toggle_profile_field(Field::ReadingDirection).unwrap();
    assert!(app.toggle_profile_field(Field::Straighten).is_err());
    assert_eq!(
        screen_tap(&mut app, field_buttons(NavigationLayout::PORTRAIT).0),
        Change::Partial
    );
    app.activate(Action::ReversePageDirection).unwrap();
    app.activate(Action::SetFixedRotation(1)).unwrap();
    let current = app.fixed.as_ref().unwrap();
    let page = current.reading.page();
    let mut before = current.reading.preferences();
    app.activate(Action::ApplyProfile(1)).unwrap();
    before.right_to_left = true;
    let current = app.fixed.as_ref().unwrap();
    assert_eq!(current.reading.page(), page);
    // Anchoring the page through its source geometry can leave float noise
    // (about 1e-14) in the pan offsets; treat it as zero.
    let mut after = current.reading.preferences();
    for offset in [&mut after.offset_x, &mut after.offset_y] {
        if offset.abs() < 1e-6 {
            *offset = 0.0;
        }
    }
    assert_eq!(after, before);
    let reopened = Reader::open(&f.root, &f.state, fonts).unwrap();
    assert_eq!(reopened.profiles, app.profiles);
}
