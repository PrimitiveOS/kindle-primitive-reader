//! Conservative additive v2 restore: never discard conflicting source data.
use super::{SavedLibrary, invalid_state};
use crate::library::{self, BackupSummary, BookState};
use std::{collections::HashMap, io};

pub(super) fn merge_libraries(
    current: &SavedLibrary,
    incoming: &SavedLibrary,
) -> io::Result<(SavedLibrary, BackupSummary)> {
    let mut books = current.books.clone();
    let mut indexes: HashMap<u64, usize> = books
        .iter()
        .enumerate()
        .map(|(i, book)| (book.id, i))
        .collect();
    let mut summary = BackupSummary::default();
    for source in &incoming.books {
        let Some(&index) = indexes.get(&source.id) else {
            if books.len() >= library::MAX_BACKUP_BOOKS {
                return Err(invalid_state("The restored library has too many books"));
            }
            indexes.insert(source.id, books.len());
            books.push(source.clone());
            summary.new_books += 1;
            continue;
        };
        let target = &mut books[index];
        if metadata(target)? != metadata(source)? {
            return Err(invalid_state(
                "A book has conflicting metadata; no backup was restored",
            ));
        }
        if let Some(position) = &source.position {
            match &target.position {
                None => target.position = Some(position.clone()),
                Some(existing) if existing == position => {}
                Some(_) => {
                    return Err(invalid_state(
                        "A book has conflicting reading positions; no backup was restored",
                    ));
                }
            }
        }
        for (&page, &point) in &source.fixed_page_positions {
            if !target.fixed_page_positions.contains_key(&page) {
                target.remember_fixed_page_position(page, point);
            }
        }
        if target.custom_contents.enabled != source.custom_contents.enabled
            || target.custom_contents.editing != source.custom_contents.editing
            || target.hidden_flows.enabled != source.hidden_flows.enabled
            || target.hidden_flows.editing != source.hidden_flows.editing
        {
            return Err(invalid_state(
                "A book has conflicting contents or flow settings",
            ));
        }
        merge_optional(
            &mut target.wikipedia_language,
            source.wikipedia_language.clone(),
            "A book has conflicting Wikipedia languages",
        )?;
        if target.dictionary_fuzzy_search == library::DictionaryFuzzySearch::Legacy {
            target.dictionary_fuzzy_search = source.dictionary_fuzzy_search;
        } else if source.dictionary_fuzzy_search != library::DictionaryFuzzySearch::Legacy
            && target.dictionary_fuzzy_search != source.dictionary_fuzzy_search
        {
            return Err(invalid_state("A book has conflicting dictionary settings"));
        }
        merge_optional(
            &mut target.rating,
            source.rating,
            "A book has conflicting ratings",
        )?;
        merge_optional(
            &mut target.review,
            source.review.clone(),
            "A book has conflicting reviews",
        )?;
        merge_optional(
            &mut target.custom_cover_path,
            source.custom_cover_path.clone(),
            "A book has conflicting custom covers",
        )?;
        if !target.imported_document_properties.is_valid()
            || !source.imported_document_properties.is_valid()
            || target
                .imported_document_properties
                .fill_missing(&source.imported_document_properties)
                != 0
        {
            return Err(invalid_state(
                "A book has conflicting imported document properties",
            ));
        }
        for mark in source.custom_contents.entries() {
            if target.custom_contents.merge_exact_v2(mark)? {
                summary.custom_chapters_added += 1;
            } else {
                summary.duplicates += 1;
            }
        }
        for point in source.hidden_flows.points() {
            if target.hidden_flows.merge_exact_v2(point)? {
                summary.custom_flow_points_added += 1;
            } else {
                summary.duplicates += 1;
            }
        }
        for mark in &source.bookmarks {
            if let Some(existing) = target
                .bookmarks
                .iter()
                .find(|m| library::same_position(&m.position, &mark.position))
            {
                if existing != mark {
                    return Err(invalid_state("A bookmark has conflicting metadata"));
                }
                summary.duplicates += 1;
            } else {
                if target.bookmarks.len() >= library::MAX_IMPORTED_MARKS {
                    return Err(invalid_state("A book has too many bookmarks"));
                }
                target.bookmarks.push(mark.clone());
                summary.bookmarks_added += 1;
            }
        }
        for mark in &source.highlights {
            if let Some(existing) = target.highlights.iter().find(|m| {
                super::super::raw_positions::same_selection(&m.selection, &mark.selection)
            }) {
                if existing != mark {
                    return Err(invalid_state("A highlight has conflicting metadata"));
                }
                summary.duplicates += 1;
            } else {
                if target.highlights.len() >= library::MAX_IMPORTED_MARKS {
                    return Err(invalid_state("A book has too many highlights"));
                }
                target.highlights.push(mark.clone());
                summary.highlights_added += 1;
            }
        }
        for mark in &source.pdf_highlights {
            if let Some(existing) = target.pdf_highlights.iter().find(|m| {
                m.page == mark.page
                    && m.bounds == mark.bounds
                    && m.continuation == mark.continuation
            }) {
                if existing != mark {
                    return Err(invalid_state("A PDF highlight has conflicting metadata"));
                }
                summary.duplicates += 1;
            } else {
                if target.pdf_highlights.len() >= library::MAX_PDF_HIGHLIGHTS {
                    return Err(invalid_state("A book has too many PDF highlights"));
                }
                target.pdf_highlights.push(mark.clone());
                summary.pdf_highlights_added += 1;
            }
        }
        target.write_pdf_highlights |= source.write_pdf_highlights;
        summary.existing_books += 1;
    }
    for collection in &incoming.collections {
        if let Some(index) = library::collection_index(&current.collections, &collection.name)
            && current.collections[index].name != collection.name
        {
            return Err(invalid_state("Collections have conflicting names"));
        }
    }
    let collections = library::merge_collections(
        &current.collections,
        &incoming.collections,
        &books,
        &mut summary,
    );
    if summary.skipped != 0 {
        return Err(invalid_state(
            "The restored collections exceed their limits",
        ));
    }
    let grid = match (current.page_browser_grid, incoming.page_browser_grid) {
        (Some(a), Some(b)) if a != b => {
            return Err(invalid_state("The page-browser defaults conflict"));
        }
        (Some(a), _) | (_, Some(a)) => Some(a),
        _ => None,
    };
    let merged = SavedLibrary {
        version: 2,
        books,
        collections,
        page_browser_grid: grid,
    };
    super::encode(&merged)?;
    Ok((merged, summary))
}

/// Compare every field that this merge does not explicitly combine.
fn metadata(state: &BookState) -> io::Result<serde_json::Value> {
    let mut state = state.clone();
    state.position = None;
    state.fixed_page_positions.clear();
    state.bookmarks.clear();
    state.highlights.clear();
    state.pdf_highlights.clear();
    state.custom_contents = Default::default();
    state.hidden_flows = Default::default();
    state.wikipedia_language = None;
    state.dictionary_fuzzy_search = library::DictionaryFuzzySearch::Legacy;
    state.rating = None;
    state.review = None;
    state.custom_cover_path = None;
    state.fixed_page_count = None;
    state.imported_document_properties = Default::default();
    serde_json::to_value(state).map_err(io::Error::other)
}

fn merge_optional<T: PartialEq>(
    target: &mut Option<T>,
    source: Option<T>,
    conflict: &'static str,
) -> io::Result<()> {
    match (&*target, source) {
        (None, Some(value)) => *target = Some(value),
        (Some(current), Some(value)) if *current != value => {
            return Err(invalid_state(conflict));
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{DocumentFormat, LibraryBook};
    use std::path::PathBuf;

    fn saved_state(rating: Option<u8>, review: Option<&str>) -> SavedLibrary {
        let entry = LibraryBook {
            path: PathBuf::from("Field Notes.epub"),
            title: "Field Notes".into(),
            author: None,
            size: 1,
            format: DocumentFormat::Epub,
            searchable: String::new(),
        };
        let mut book = BookState::new(&entry, 7);
        book.rating = rating;
        book.review = review.map(str::to_owned);
        SavedLibrary {
            version: 2,
            books: vec![book],
            collections: Vec::new(),
            page_browser_grid: None,
        }
    }

    #[test]
    fn v2_backup_merge_adopts_missing_rating_review_and_book_properties_but_rejects_conflicts() {
        let current = saved_state(None, None);
        let mut incoming = saved_state(Some(4), Some("Worth rereading"));
        incoming.books[0].imported_document_properties =
            crate::koreader_sidecar::SidecarDocumentProperties {
                title: Some("Curated title".into()),
                authors: Some("Ada Reader".into()),
                series: Some("Field Guide".into()),
                series_index: Some("2".into()),
                language: None,
                keywords: None,
                description: None,
            };
        let (merged, summary) = merge_libraries(&current, &incoming).unwrap();
        assert_eq!(summary.existing_books, 1);
        assert_eq!(merged.books[0].rating, Some(4));
        assert_eq!(merged.books[0].review.as_deref(), Some("Worth rereading"));
        assert_eq!(
            merged.books[0]
                .imported_document_properties
                .authors
                .as_deref(),
            Some("Ada Reader")
        );

        let current = saved_state(Some(2), Some("Current review"));
        assert!(merge_libraries(&current, &incoming).is_err());

        let mut current = saved_state(None, None);
        current.books[0].imported_document_properties.title = Some("Different title".into());
        assert!(merge_libraries(&current, &incoming).is_err());
    }

    #[test]
    fn v2_backup_merge_adds_missing_fixed_page_positions_without_replacing_current_values() {
        let mut current = saved_state(None, None);
        current.books[0].remember_fixed_page_position(3, 0.25);
        let mut incoming = saved_state(None, None);
        incoming.books[0].remember_fixed_page_position(3, 0.75);
        incoming.books[0].remember_fixed_page_position(9, 0.5);

        let (merged, _) = merge_libraries(&current, &incoming).unwrap();
        assert_eq!(merged.books[0].fixed_page_positions.get(&3), Some(&0.25));
        assert_eq!(merged.books[0].fixed_page_positions.get(&9), Some(&0.5));
    }
}
