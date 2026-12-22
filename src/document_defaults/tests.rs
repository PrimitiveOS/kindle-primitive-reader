use super::*;
use crate::fixed_text::PdfTextRect;

struct TestDirectory(PathBuf);
impl TestDirectory {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "reader-document-defaults-{}-{time}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fixed_templates_exclude_geometry_and_reuse_only_the_current_books_geometry() {
    let source = FixedPreferences {
        zoom: 3,
        zoom_columns_tenths: Some(25),
        zoom_rows_tenths: Some(15),
        zoom_fit_axis: Some(crate::library::FixedContentFit::Height),
        turns: 1,
        crop: Some(PdfTextRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.8,
            y1: 0.9,
        }),
        offset_x: 72.,
        offset_y: -42.,
        scan_contrast: true,
        ..Default::default()
    };
    let template = FixedDefaults::from_view(source);
    let value = serde_json::to_value(template).unwrap();
    for key in ["crop", "offset_x", "offset_y"] {
        assert!(value.get(key).is_none());
    }
    let new = template.apply(FixedPreferences::default());
    assert_eq!(new.crop, None);
    assert_eq!((new.offset_x, new.offset_y), (0., 0.));
    let current = FixedPreferences {
        offset_x: -19.,
        offset_y: 23.,
        crop: source.crop,
        ..Default::default()
    };
    let reset = template.apply(current);
    assert_eq!(
        (reset.crop, reset.offset_x, reset.offset_y),
        (current.crop, current.offset_x, current.offset_y)
    );
    assert_eq!((reset.zoom, reset.turns, reset.scan_contrast), (3, 1, true));
    assert_eq!(reset.zoom_columns_tenths, Some(25));
    assert_eq!(reset.zoom_rows_tenths, Some(15));
    assert_eq!(
        reset.zoom_fit_axis,
        Some(crate::library::FixedContentFit::Height)
    );
}

#[test]
fn new_fixed_documents_default_to_the_stock_page_width_mode() {
    let preferences = FixedDefaults::default().apply(FixedPreferences::default());
    assert!(preferences.width_fit);
    assert!(!preferences.height_fit);
    assert!(preferences.content_fit.is_none());
    assert!(preferences.is_valid());
}

#[test]
fn paged_formats_first_open_trimmed_to_content_width_like_koreader() {
    use crate::library::{DocumentFormat, FixedContentFit};

    for format in [
        DocumentFormat::Pdf,
        DocumentFormat::Djvu,
        DocumentFormat::Cbz,
    ] {
        let preferences = FixedDefaults::for_format(format).apply(FixedPreferences::default());
        assert_eq!(preferences.content_fit, Some(FixedContentFit::Width));
        assert_eq!(preferences.zoom_fit_axis, Some(FixedContentFit::Width));
        assert!(!preferences.width_fit && !preferences.height_fit);
        assert!(!preferences.manual_zoom && preferences.zoom == 0);
        assert!(preferences.is_valid());
    }
    // Fixed-layout EPUB is shown whole by CREngine, not by the paging zoom.
    let epub = FixedDefaults::for_format(DocumentFormat::Epub).apply(FixedPreferences::default());
    assert!(epub.width_fit);
    assert!(epub.content_fit.is_none());
}

#[test]
fn fixed_reflow_direction_defaults_to_ltr_and_round_trips_rtl() {
    use crate::library::FixedReflowDirection;

    let defaults = FixedDefaults::default().apply(FixedPreferences::default());
    assert_eq!(
        defaults.fixed_reflow_direction.unwrap_or_default(),
        FixedReflowDirection::LeftToRight
    );

    let template = FixedDefaults::from_view(FixedPreferences {
        fixed_reflow_direction: Some(FixedReflowDirection::RightToLeft),
        ..FixedPreferences::default()
    });
    let reopened: FixedDefaults =
        serde_json::from_slice(&serde_json::to_vec(&template).unwrap()).unwrap();
    assert_eq!(
        reopened
            .apply(FixedPreferences::default())
            .fixed_reflow_direction,
        Some(FixedReflowDirection::RightToLeft)
    );
}

#[test]
fn fixed_text_reflow_direction_defaults_to_ltr_and_round_trips_tb_rtl() {
    use crate::library::{FixedReflowDirection, FixedTextReflowDirection};

    let defaults = FixedDefaults::default().apply(FixedPreferences::default());
    assert_eq!(
        defaults.fixed_text_reflow_direction.unwrap_or_default(),
        FixedTextReflowDirection::LeftToRight
    );

    let template = FixedDefaults::from_view(FixedPreferences {
        fixed_text_reflow_direction: Some(FixedTextReflowDirection::TopToBottomRightToLeft),
        ..FixedPreferences::default()
    });
    let reopened: FixedDefaults =
        serde_json::from_slice(&serde_json::to_vec(&template).unwrap()).unwrap();
    assert_eq!(
        reopened
            .apply(FixedPreferences::default())
            .fixed_text_reflow_direction,
        Some(FixedTextReflowDirection::TopToBottomRightToLeft)
    );

    let migrated = FixedDefaults::from_view(FixedPreferences {
        fixed_reflow_direction: Some(FixedReflowDirection::RightToLeft),
        ..FixedPreferences::default()
    });
    assert_eq!(
        migrated
            .apply(FixedPreferences::default())
            .fixed_text_reflow_direction,
        Some(FixedTextReflowDirection::RightToLeft)
    );
}

#[test]
fn fixed_reflow_quality_round_trips_through_document_defaults() {
    use crate::library::FixedReflowQuality;

    let template = FixedDefaults::from_view(FixedPreferences {
        fixed_reflow_quality: Some(FixedReflowQuality::High),
        ..FixedPreferences::default()
    });
    let reopened: FixedDefaults =
        serde_json::from_slice(&serde_json::to_vec(&template).unwrap()).unwrap();
    assert_eq!(
        reopened
            .apply(FixedPreferences::default())
            .fixed_reflow_quality,
        Some(FixedReflowQuality::High)
    );
    assert!(
        FixedDefaults::default()
            .apply(FixedPreferences::default())
            .fixed_reflow_quality
            .is_none()
    );
}

#[test]
fn fixed_auto_turn_defaults_load_legacy_values_and_round_trip_pan_settings() {
    let legacy: FixedDefaults = serde_json::from_str(r#"{"zoom":2,"right_to_left":true}"#).unwrap();
    assert_eq!(legacy.zoom_overlap_h, 40);
    assert_eq!(legacy.zoom_overlap_v, 40);
    assert!(!legacy.zoom_direction_vertical);
    assert!(!legacy.zoom_bottom_to_top);

    let configured: FixedDefaults = serde_json::from_str(
        r#"{"zoom_overlap_h":25,"zoom_overlap_v":70,"zoom_direction_vertical":true,"zoom_bottom_to_top":true}"#,
    )
    .unwrap();
    let saved = serde_json::to_vec(&configured).unwrap();
    let reopened: FixedDefaults = serde_json::from_slice(&saved).unwrap();
    assert_eq!(reopened, configured);
    let applied = reopened.apply(FixedPreferences::default());
    assert_eq!(applied.zoom_overlap_h(), 25);
    assert_eq!(applied.zoom_overlap_v(), 70);
    assert!(applied.zoom_direction_vertical());
    assert!(applied.zoom_bottom_to_top());
    assert!(applied.is_valid());
}

#[test]
fn defaults_are_optional_distinct_atomic_and_retained_across_reopening() {
    let root = TestDirectory::new();
    let path = root.0.join(FILE);
    let mut store = Store::load(path.clone());
    assert!(!path.exists());
    assert!(store.problem.is_none());
    let mut templates = store.templates.clone();
    templates.reflow = Some(BookPreferences {
        font_size: Some(59.),
        scroll: true,
        ..Default::default()
    });
    templates.fixed = Some(FixedDefaults::from_view(FixedPreferences {
        zoom: 2,
        right_to_left: true,
        ..Default::default()
    }));
    let mut invalid = templates.clone();
    invalid.reflow.as_mut().unwrap().font_size = Some(f32::NAN);
    assert!(store.save(invalid).is_err());
    assert!(!path.exists());
    store.save(templates.clone()).unwrap();
    assert_eq!(Store::load(path.clone()).templates, templates);
    let bytes = fs::read(&path).unwrap();
    validate_backup(&bytes).unwrap();
    // Serde JSON may turn nonfinite floats into null. Validate every typed
    // floating field before serialization and preserve the existing file/model.
    for field in 0..5 {
        let mut invalid = templates.clone();
        let prefs = invalid.reflow.as_mut().unwrap();
        match field {
            0 => prefs.font_size = Some(f32::NAN),
            1 => prefs.line_height = Some(f32::INFINITY),
            2 => prefs.word_spacing = f32::NAN,
            3 => prefs.letter_spacing = f32::NEG_INFINITY,
            _ => prefs.font_weight_delta = Some(f32::NAN),
        }
        assert!(store.save(invalid).is_err());
        assert_eq!(store.templates, templates);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    // A failure at the final destination must not commit new in-memory defaults.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let mut changed = templates.clone();
    changed.reflow = None;
    assert!(store.save(changed).is_err());
    assert_eq!(store.templates, templates);
    assert!(path.is_dir());
}

#[test]
fn directory_defaults_resolve_the_nearest_folder_per_format_and_persist_safely() {
    let root = TestDirectory::new();
    let path = root.0.join(FILE);
    let mut store = Store::load(path.clone());
    let global_reflow = BookPreferences {
        font_size: Some(42.),
        ..BookPreferences::for_new_reflow()
    };
    let parent_fixed = FixedDefaults::from_view(FixedPreferences {
        zoom: 2,
        ..FixedPreferences::default()
    });
    let mut templates = store.templates.clone();
    templates.reflow = Some(global_reflow.clone());
    templates.directories = vec![
        DirectoryDefaults {
            path: PathBuf::from("Books"),
            reflow: Some(BookPreferences {
                font_size: Some(58.),
                ..BookPreferences::for_new_reflow()
            }),
            fixed: Some(parent_fixed),
        },
        DirectoryDefaults {
            path: PathBuf::from("Books/Series"),
            reflow: Some(BookPreferences {
                font_size: Some(64.),
                ..BookPreferences::for_new_reflow()
            }),
            fixed: None,
        },
    ];
    validate_templates(&templates).unwrap();
    store.save(templates.clone()).unwrap();
    let store = Store::load(path.clone());
    assert_eq!(
        store
            .reflow_for(Path::new("Books/Series/Book.epub"))
            .unwrap()
            .font_size,
        Some(64.)
    );
    assert_eq!(
        store
            .reflow_for(Path::new("Books/Standalone.txt"))
            .unwrap()
            .font_size,
        Some(58.)
    );
    assert_eq!(
        store
            .reflow_for(Path::new("Other/Book.txt"))
            .unwrap()
            .font_size,
        Some(42.)
    );
    assert_eq!(
        store
            .fixed_for(Path::new("Books/Series/Scan.pdf"))
            .unwrap()
            .zoom,
        2
    );

    let mut store = Store::load(path.clone());
    store
        .save_directory_reflow(
            Path::new("Books/Series"),
            BookPreferences {
                font_size: Some(70.),
                ..BookPreferences::for_new_reflow()
            },
        )
        .unwrap();
    store
        .save_directory_fixed(Path::new("Books/Series"), FixedDefaults::default())
        .unwrap();
    assert_eq!(store.templates.directories.len(), 2);
    assert!(store.templates.directories[1].fixed.is_some());
    assert_eq!(Store::load(path.clone()).templates, store.templates);
    store.clear_directory(Path::new("Books/Series")).unwrap();
    assert_eq!(store.templates.directories.len(), 1);
}

#[test]
fn directory_defaults_reject_unsafe_and_duplicate_paths() {
    for path in [
        PathBuf::from("../Private"),
        PathBuf::from("/Books"),
        PathBuf::from(".hidden"),
        PathBuf::from("Books\\Escape"),
    ] {
        assert!(!valid_directory(&path), "{}", path.display());
    }
    let defaults = DirectoryDefaults {
        path: PathBuf::from("Books"),
        reflow: Some(BookPreferences::for_new_reflow()),
        fixed: None,
    };
    let mut duplicate = Templates::default();
    duplicate.directories = vec![defaults.clone(), defaults];
    assert!(validate_templates(&duplicate).is_err());
    let legacy: Templates =
        serde_json::from_str(r#"{"version":1,"reflow":null,"fixed":null}"#).unwrap();
    assert!(legacy.directories.is_empty());
}

#[test]
fn document_preferences_accept_and_validate_a_specific_ttc_face_reference() {
    let valid = BookPreferences {
        font_file: Some("families/Source Serif.ttc#face=3".into()),
        ..BookPreferences::default()
    };
    assert!(validate_preferences(&valid).is_ok());

    for font_file in [
        "../Source Serif.ttc#face=3",
        "families/Source Serif.ttf#face=3",
        "families/Source Serif.ttc#face=bad",
    ] {
        let invalid = BookPreferences {
            font_file: Some(font_file.into()),
            ..BookPreferences::default()
        };
        assert!(validate_preferences(&invalid).is_err(), "{font_file}");
    }
}

#[test]
fn unreadable_future_oversized_or_symlinked_defaults_are_preserved_read_only() {
    let root = TestDirectory::new();
    let path = root.0.join(FILE);
    for bytes in [
        b"{bad".to_vec(),
        br#"{"version":2,"reflow":null,"fixed":null}"#.to_vec(),
        vec![b' '; MAX_BYTES as usize + 1],
    ] {
        fs::write(&path, &bytes).unwrap();
        let mut store = Store::load(path.clone());
        assert!(store.problem.is_some());
        assert!(store.save(Templates::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::remove_file(&path).unwrap();
    let target = root.0.join("outside.json");
    fs::write(&target, b"preserve").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let mut store = Store::load(path);
    assert!(store.problem.is_some());
    assert!(store.save(Templates::default()).is_err());
    assert_eq!(fs::read(target).unwrap(), b"preserve");
}

#[test]
fn backup_and_profile_validators_share_exact_ranges_without_resolving_font_files() {
    for prefs in [
        BookPreferences {
            font_size: Some(11.),
            ..Default::default()
        },
        BookPreferences {
            line_height: Some(4.),
            ..Default::default()
        },
        BookPreferences {
            font_file: Some("../Font.ttf".into()),
            ..Default::default()
        },
        BookPreferences {
            font_gamma_index: Some(255),
            ..Default::default()
        },
        BookPreferences {
            word_spacing: f32::NAN,
            ..Default::default()
        },
    ] {
        assert!(validate_preferences(&prefs).is_err());
    }
    validate_preferences(&BookPreferences {
        font_file: Some("Not installed yet.otf".into()),
        ..Default::default()
    })
    .unwrap();
    for json in [
        r#"{"version":1,"fixed":{"crop":{"x0":0,"x1":1,"y0":0,"y1":1}}}"#,
        r#"{"version":1,"fixed":{"zoom":255}}"#,
        r#"{"version":1,"fixed":{"turns":4}}"#,
        r#"{"version":1,"fixed":{"offset_x":2}}"#,
        r#"{"version":1,"fixed":{"width_fit":true,"height_fit":true}}"#,
    ] {
        assert!(validate_backup(json.as_bytes()).is_err(), "{json}");
    }
    validate_backup(br#"{"version":1,"reflow":null,"fixed":null}"#).unwrap();
}
