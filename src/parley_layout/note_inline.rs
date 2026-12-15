//! One layout paragraph may reference several immutable source blocks.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use crate::{
    Line, Settings, Source,
    book_style::{Style, pseudo::Run},
    flow_projection::{Affinity, OwnedProjection, Projection},
    flow_view::{ChapterFlow, LayoutImage, LayoutRuby, TextBackground},
    footnotes::in_page::Targets,
    source::StyledText,
    table_layout::{Cell, TableKey},
};

use super::inline_blocks::generated;

const MAX_BLOCKS: usize = 256;
const MAX_BYTES: usize = 32 * 1024;

#[cfg(test)]
mod run_in_tests {
    use super::*;

    #[test]
    fn run_in_title_joins_its_next_sibling_and_keeps_source_locations() {
        let source = Source::parse(
            r#"<html><body><aside><section><h2><p>Entry</p></h2><p>Definition text.</p></section></aside></body></html>"#,
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let host = source
            .elements
            .iter()
            .position(|element| element.tag == "h2")
            .unwrap();
        let mut styles = (0..source.elements.len())
            .map(|_| Style::default())
            .collect::<Vec<_>>();
        styles[host].display = crate::book_style::flow::Display::RunIn;
        styles[source.blocks[1].element].display = crate::book_style::flow::Display::Block;
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = run_ins(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];

        assert_eq!(fragment.element, source.blocks[1].element);
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.layout.text, "Entry Definition text.");
        assert_eq!(fragment.locked_spacing_ranges, [5..6]);
        assert_eq!(
            fragment.layout.source_location(0, Affinity::After),
            Some((source.blocks[0].key, 0))
        );
        let definition = fragment.layout.text.find("Definition").unwrap();
        assert_eq!(
            fragment.layout.source_location(definition, Affinity::After),
            Some((source.blocks[1].key, 0))
        );
    }

    #[test]
    fn vertical_run_in_title_joins_its_next_sibling_and_keeps_source_locations() {
        let source = Source::parse(
            r#"<html><body><aside><section><h2><p>Entry</p></h2><p>Definition text.</p></section></aside></body></html>"#,
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let host = source
            .elements
            .iter()
            .position(|element| element.tag == "h2")
            .unwrap();
        let mut styles = (0..source.elements.len())
            .map(|_| Style::default())
            .collect::<Vec<_>>();
        for style in &mut styles {
            style.writing_mode = crate::book_style::WritingMode::VerticalRl;
        }
        styles[host].display = crate::book_style::flow::Display::RunIn;
        styles[source.blocks[1].element].display = crate::book_style::flow::Display::Block;
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = vertical_run_ins(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];

        assert_eq!(fragment.element, source.blocks[1].element);
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.layout.text, "Entry Definition text.");
        assert_eq!(
            fragment.layout.source_location(0, Affinity::After),
            Some((source.blocks[0].key, 0))
        );
        let definition = fragment.layout.text.find("Definition").unwrap();
        assert_eq!(
            fragment.layout.source_location(definition, Affinity::After),
            Some((source.blocks[1].key, 0))
        );
    }

    #[test]
    fn run_in_title_stays_separate_before_an_inline_sibling() {
        let source = Source::parse(
            r#"<html><body><aside><section><h2><p>Entry</p></h2><p>Definition text.</p></section></aside></body></html>"#,
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let host = source
            .elements
            .iter()
            .position(|element| element.tag == "h2")
            .unwrap();
        let mut styles = (0..source.elements.len())
            .map(|_| Style::default())
            .collect::<Vec<_>>();
        styles[host].display = crate::book_style::flow::Display::RunIn;
        styles[source.blocks[1].element].display = crate::book_style::flow::Display::Inline;

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = run_ins(&source, &styles, &flow, &BTreeMap::new()).unwrap();

        assert!(joined.is_empty());
    }
}

#[cfg(test)]
mod list_marker_tests {
    use super::*;

    #[test]
    fn joined_inside_list_keeps_each_generated_marker_source_free() {
        let source = Source::parse(
            "<html><body><aside><ul><li>First entry wraps as needed.</li><li>Second entry.</li></ul></aside></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let mut styles = vec![Style::default(); source.elements.len()];
        for (element, style) in source.elements.iter().zip(&mut styles) {
            if element.tag == "li" {
                // Markers belong to list items (CSS display: list-item).
                style.display = crate::book_style::flow::Display::ListItem;
                style.marker = crate::list_marker::MarkerKind::Decimal;
                style.marker_position = crate::list_marker::MarkerPosition::Inside;
            }
        }
        let owner = source
            .elements
            .iter()
            .position(|element| element.tag == "ul")
            .unwrap();
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = join(
            &source,
            &styles,
            &flow,
            0..source.blocks.len(),
            owner,
            None,
            &HashMap::new(),
            None,
            None,
            None,
            None,
            true,
            false,
            false,
            false,
            false,
            false,
            crate::book_style::WritingMode::Horizontal,
        )
        .unwrap()
        .unwrap();

        assert!(joined.layout.text.starts_with("1.\u{a0}First"));
        assert!(joined.layout.text.contains("2.\u{a0}Second"));
        let first = joined.layout.text.find("First").unwrap();
        let second = joined.layout.text.find("Second").unwrap();
        assert_eq!(
            joined.layout.source_location(first, Affinity::After),
            Some((source.blocks[0].key, 0))
        );
        assert_eq!(
            joined.layout.source_location(second, Affinity::After),
            Some((source.blocks[1].key, 0))
        );
        assert_eq!(joined.layout.source_location(0, Affinity::After), None);
    }
}

#[cfg(test)]
mod inline_display_tests {
    use super::*;
    use crate::book_style::flow::Display;

    fn joined_text(xhtml: &str) -> String {
        let source = Source::parse(xhtml).unwrap();
        assert_eq!(source.blocks.len(), 2);
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        joined[&0].layout.text.clone()
    }

    #[test]
    fn adjacent_native_blocks_demoted_to_inline_reflow_without_inventing_space() {
        let source = Source::parse(
            "<html><body><div><p id='first'>Hello</p><p id='second'>World</p><p id='after'>After.</p></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 3);
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let first = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("first"))
            .unwrap();
        let second = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("second"))
            .unwrap();
        styles[first].display = Display::Inline;
        styles[second].display = Display::Inline;

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];
        assert_eq!(fragment.element, source.elements[first].parent.unwrap());
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.layout.text, "HelloWorld");
        assert_eq!(
            fragment.layout.source_location(0, Affinity::After),
            Some((source.blocks[0].key, 0))
        );
        assert_eq!(
            fragment.layout.source_location(5, Affinity::After),
            Some((source.blocks[1].key, 0))
        );
    }

    #[test]
    fn inline_reflow_keeps_direct_text_runs_around_demoted_blocks() {
        let source = Source::parse(
            "<html><body><div id='container'>Before <p id='first'>middle</p> between <p id='second'>end</p> after</div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let mut reclassified = Vec::new();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
            reclassified.push(element);
        }
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = joined
            .get(&0)
            .expect("direct text joins the demoted blocks");
        let container = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("container"))
            .unwrap();

        assert_eq!(fragment.element, container);
        assert_eq!(fragment.end_index, source.blocks.len());
        let mut previous = 0;
        for word in ["Before", "middle", "between", "end", "after"] {
            let offset = fragment.layout.text[previous..]
                .find(word)
                .map(|offset| previous + offset)
                .unwrap_or_else(|| panic!("joined inline text is missing {word:?}"));
            previous = offset + word.len();
        }

        for (word, expected_element) in [
            ("Before", None),
            ("middle", Some(reclassified[0])),
            ("between", None),
            ("end", Some(reclassified[1])),
            ("after", None),
        ] {
            let offset = fragment.layout.text.find(word).unwrap();
            let (block, _) = fragment
                .layout
                .source_location(offset, Affinity::After)
                .expect("source text retains an anchor");
            let source_block = source
                .blocks
                .iter()
                .find(|candidate| candidate.key == block)
                .unwrap();
            if let Some(element) = expected_element {
                assert_eq!(source_block.element, element, "source owner for {word}");
            } else {
                assert!(source.elements[source_block.element].anonymous);
            }
        }
    }

    #[test]
    fn inline_reflow_composes_container_pseudo_text_once_at_flow_edges() {
        let source = Source::parse(
            "<html><body><div id='container'>opening <p id='first'>A</p> middle <p id='second'>B</p> closing</div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let container = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("container"))
            .unwrap();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        styles[container].generated = Some(Arc::new([
            Some(crate::book_style::pseudo::Generated {
                text: "START ".into(),
                style: Style::default(),
                block: false,
                inline_block: false,
                margins: [None; 2],
            }),
            Some(crate::book_style::pseudo::Generated {
                text: " END".into(),
                style: Style::default(),
                block: false,
                inline_block: false,
                margins: [None; 2],
            }),
        ]));

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];

        assert_eq!(fragment.layout.text, "START opening A middle B closing END");
        assert_eq!(fragment.layout.text.matches("START").count(), 1);
        assert_eq!(fragment.layout.text.matches("END").count(), 1);
        let middle_block = source
            .blocks
            .iter()
            .find(|block| source.elements[block.element].anonymous && block.text.contains("middle"))
            .expect("middle direct-text wrapper remains a canonical source block");
        assert_eq!(
            fragment
                .layout
                .source_location(
                    fragment.layout.text.find("middle").unwrap(),
                    Affinity::After
                )
                .map(|(block, _)| block),
            Some(middle_block.key)
        );
    }

    #[test]
    fn unrelated_table_does_not_disable_demoted_inline_flow() {
        let source = Source::parse(
            "<html><body><table><tr><td>Table text</td></tr></table><div><p id='first'>Hello</p><p id='second'>World</p></div></body></html>",
        )
        .unwrap();
        assert!(!source.table_cells.is_empty());
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let mut block_indices = Vec::new();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
            block_indices.push(
                source
                    .blocks
                    .iter()
                    .position(|block| block.element == element)
                    .unwrap(),
            );
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&block_indices[0]];
        assert_eq!(fragment.end_index, block_indices[1] + 1);
        assert_eq!(fragment.layout.text, "HelloWorld");
        assert_eq!(
            fragment.layout.source_location(5, Affinity::After),
            Some((source.blocks[block_indices[1]].key, 0))
        );
    }

    #[test]
    fn inline_reflow_retains_source_whitespace_at_block_boundaries() {
        for xhtml in [
            "<html><body><div><p id='first'>Hello </p><p id='second'>World</p></div></body></html>",
            "<html><body><div><p id='first'>Hello</p> <p id='second'>World</p></div></body></html>",
            "<html><body><div><p id='first'>Hello</p><p id='second'> World</p></div></body></html>",
        ] {
            assert_eq!(joined_text(xhtml), "Hello World");
        }
    }

    #[test]
    fn inline_reflow_composes_demoted_blocks_through_plain_inline_wrappers() {
        let source = Source::parse(
            "<html><body><div><span><p id='first'>Hello</p></span><span><p id='second'>World</p></span></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let mut block_elements = Vec::new();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
            block_elements.push(element);
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];
        let container = source.elements[block_elements[0]]
            .parent
            .and_then(|element| source.elements[element].parent)
            .unwrap();
        assert_eq!(fragment.element, container);
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.layout.text, "HelloWorld");
        assert_eq!(
            fragment.layout.source_location(5, Affinity::After),
            Some((source.blocks[1].key, 0))
        );
    }

    #[test]
    fn inline_reflow_keeps_simple_image_inside_decorated_wrapper() {
        let source = Source::parse(
            "<html><body><div><span id='wrapper'><p id='first'>Before <img src='../images/beacon.svg' alt='beacon'/> after</p></span><p id='second'>Following.</p></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        assert_eq!(source.blocks[0].images.len(), 1);

        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        styles[wrapper].padding[0] = crate::book_style::CssLength::Pixels(2.0);
        styles[wrapper].background = Some(216);

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.images.len(), 1);
        assert_eq!(fragment.images[0].1.href, "../images/beacon.svg");
        assert_eq!(fragment.images[0].2, Some(216));
        assert!(fragment.layout.text.contains("Before"));
        assert!(fragment.layout.text.contains("Following."));
    }

    #[test]
    fn inline_reflow_keeps_ruby_inside_decorated_wrapper() {
        let source = Source::parse(
            "<html><body><div><span id='wrapper'><p id='first'><ruby>日本<rt id='reading'>にほん</rt></ruby> coast.</p></span><p id='second'>Following.</p></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        assert_eq!(source.blocks[0].ruby.len(), 1);

        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("wrapper"))
            .unwrap();
        styles[wrapper].padding[0] = crate::book_style::CssLength::Pixels(2.0);
        styles[wrapper].background = Some(216);

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&0];
        assert_eq!(fragment.end_index, 2);
        assert_eq!(fragment.ruby.len(), 1);
        assert_eq!(fragment.ruby[0].background, Some(216));
        assert!(fragment.layout.text.contains("日本"));
        assert!(fragment.layout.text.contains("Following."));
    }

    #[test]
    fn inline_reflow_retains_whitespace_between_nested_inline_wrappers() {
        let source = Source::parse(
            "<html><body><div><span><p id='first'>Hello</p></span> <span><p id='second'>World</p></span></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        assert_eq!(joined[&0].layout.text, "Hello World");
    }

    #[test]
    fn inline_reflow_joins_wrappers_whose_padding_it_represents() {
        let source = Source::parse(
            "<html><body><div><span><p id='first'>Hello</p></span><span><p id='second'>World</p></span></div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        let wrapper = source
            .elements
            .iter()
            .position(|element| element.tag == "span")
            .unwrap();
        styles[wrapper].padding[0] = crate::book_style::CssLength::Pixels(1.0);

        // Decorated wrappers are now drawn as inline boxes, so their padding no
        // longer forces the separate-paragraph fallback.
        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        // No whitespace separates the two spans in the source.
        assert_eq!(joined[&0].layout.text, "HelloWorld");
    }

    #[test]
    fn inline_reflow_joins_explicit_rtl_paragraphs_with_source_mapping() {
        let source = Source::parse(
            "<html><body><div><p id='first'>سلام</p><p id='second'>عالم</p></div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let host = source
            .elements
            .iter()
            .position(|element| element.tag == "div")
            .unwrap();
        styles[host].direction = parley::BaseDirection::Rtl;
        let mut block_indices = Vec::new();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
            styles[element].direction = parley::BaseDirection::Rtl;
            block_indices.push(
                source
                    .blocks
                    .iter()
                    .position(|block| block.element == element)
                    .unwrap(),
            );
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        let fragment = &joined[&block_indices[0]];
        assert_eq!(fragment.element, host);
        assert_eq!(fragment.layout.text, "سلامعالم");
        assert_eq!(
            fragment
                .layout
                .source_location("سلام".len(), Affinity::After),
            Some((source.blocks[block_indices[1]].key, 0))
        );
    }

    #[test]
    fn inline_reflow_keeps_auto_direction_rtl_paragraphs_separate() {
        let source = Source::parse(
            "<html><body><div><p id='first'>سلام</p><p id='second'>عالم</p></div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        assert!(joined.is_empty());
    }

    #[test]
    fn inline_reflow_keeps_mixed_direction_paragraphs_separate() {
        let source = Source::parse(
            "<html><body><div><p id='first'>سلام</p><p id='second'>Hello</p></div></body></html>",
        )
        .unwrap();
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        let host = source
            .elements
            .iter()
            .position(|element| element.tag == "div")
            .unwrap();
        styles[host].direction = parley::BaseDirection::Rtl;
        for (id, direction) in [
            ("first", parley::BaseDirection::Rtl),
            ("second", parley::BaseDirection::Ltr),
        ] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
            styles[element].direction = direction;
        }

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        assert!(joined.is_empty());
    }

    #[test]
    fn inline_reflow_does_not_restore_whitespace_from_a_suppressed_sibling() {
        let source = Source::parse(
            "<html><body><div><p id='first'>Hello</p><span id='hidden'> </span><p id='second'>World</p></div></body></html>",
        )
        .unwrap();
        assert_eq!(source.blocks.len(), 2);
        let mut styles: Vec<_> = source
            .elements
            .iter()
            .map(|element| Style {
                display: Display::native(&element.tag),
                ..Style::default()
            })
            .collect();
        for id in ["first", "second"] {
            let element = source
                .elements
                .iter()
                .position(|element| element.id.as_deref() == Some(id))
                .unwrap();
            styles[element].display = Display::Inline;
        }
        let hidden = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("hidden"))
            .unwrap();
        styles[hidden].flow.suppressed = true;

        let flow = ChapterFlow::from_styles(&source, &styles).unwrap();
        let joined = inline_display_runs(&source, &styles, &flow, &BTreeMap::new()).unwrap();
        assert_eq!(joined[&0].layout.text, "HelloWorld");
    }
}

#[cfg(test)]
mod tests;

pub(crate) struct Fragment<'a> {
    pub(crate) element: usize,
    pub(crate) end_index: usize,
    pub(crate) runs: Vec<StyledText>,
    /// Synthetic paragraph boundaries used by bounded multi-block floats.
    pub(crate) block_breaks: Vec<usize>,
    /// Source block indices on either side of each synthetic boundary.
    pub(crate) block_break_slots: Vec<(usize, usize)>,
    // The box uses the joined paragraph's offset and the original image's owner.
    // A simple wrapper fill is also carried as the matte for transparent media.
    pub(crate) images: Vec<(usize, LayoutImage<'a>, Option<u8>, Option<Cell>)>,
    pub(crate) ruby: Vec<LayoutRuby<'a>>,
    pub(crate) generated: Vec<Run<'a>>,
    pub(crate) generated_decorations: Vec<generated::DecorationRange<'a>>,
    pub(crate) backgrounds: Vec<TextBackground>,
    pub(crate) table: Option<Table>,
    pub(crate) layout: Arc<JoinedNote>,
    /// Synthetic run-in spaces whose width is locked by CRE during condensing.
    pub(crate) locked_spacing_ranges: Vec<Range<usize>>,
}

#[derive(Clone)]
pub(crate) struct Table {
    pub(crate) key: TableKey,
    pub(crate) element: usize,
    pub(crate) row_sources: Option<Vec<crate::table_layout::TableRowSource>>,
    pub(crate) inline_tracks: Option<crate::publisher_padding::InlineTracks>,
    pub(crate) cells: Vec<(usize, Range<usize>, Cell)>,
    pub(crate) inline_blocks: Vec<InlineTableInlineBlock>,
    pub(crate) markers: Vec<TableMarker>,
    pub(crate) flow_breaks: Vec<TableFlowBreak>,
    pub(crate) children: Vec<NestedTable>,
    pub(crate) captions: Vec<TableCaption>,
}

fn table_root_element(source: &Source, element: usize, key: TableKey) -> Option<usize> {
    let root = match key {
        TableKey::Css(root) => root,
        TableKey::Native(_) => source
            .table_cells
            .iter()
            .filter(|(_, cell)| cell.table == key)
            .find_map(|(owner, _)| {
                std::iter::successors(Some(*owner), |&index| {
                    source.elements.get(index).and_then(|node| node.parent)
                })
                .find(|&ancestor| {
                    source
                        .elements
                        .get(ancestor)
                        .is_some_and(|node| node.tag == "table")
                })
            })?,
    };
    std::iter::successors(Some(element), |&index| {
        source.elements.get(index).and_then(|node| node.parent)
    })
    .any(|ancestor| ancestor == root)
    .then_some(root)
}

fn table_path_to_primary(
    tables: &crate::table_layout::TableFlow<'_>,
    source: &Source,
    descendant: TableKey,
    primary: TableKey,
) -> Option<Vec<(usize, Cell, TableKey)>> {
    let mut current = descendant;
    let mut path = Vec::new();
    for _ in 0..=MAX_BLOCKS {
        if current == primary {
            path.reverse();
            return Some(path);
        }
        let (host_element, host_cell) = tables.parent_cell_for_table(source, current)?;
        path.push((host_element, host_cell, current));
        current = host_cell.table;
    }
    None
}

fn table_is_nested_in(
    tables: &crate::table_layout::TableFlow<'_>,
    source: &Source,
    descendant: TableKey,
    primary: TableKey,
) -> bool {
    descendant != primary && table_path_to_primary(tables, source, descendant, primary).is_some()
}

fn table_cell(
    block: &crate::source::Block,
    tables: Option<&crate::table_layout::TableFlow<'_>>,
) -> Option<Cell> {
    tables.map_or(block.table_cell, |tables| tables.block_cell(block))
}

fn table_owner(
    source: &Source,
    block: &crate::source::Block,
    tables: Option<&crate::table_layout::TableFlow<'_>>,
) -> Option<usize> {
    if let Some(cell) = table_cell(block, tables) {
        return table_root_element(source, block.element, cell.table);
    }
    std::iter::successors(Some(block.element), |&index| {
        source.elements.get(index).and_then(|node| node.parent)
    })
    .find(|&ancestor| {
        source
            .elements
            .get(ancestor)
            .is_some_and(|node| node.tag == "table")
            || tables.is_some_and(|tables| tables.css_root(ancestor))
    })
}

fn table_cell_element(
    source: &Source,
    block: &crate::source::Block,
    cell: Cell,
    tables: Option<&crate::table_layout::TableFlow<'_>>,
) -> Option<usize> {
    if let Some(tables) = tables
        && let Some(owner) = tables.css_owner(block.element)
        && tables.cell(owner) == Some(cell)
    {
        return Some(owner);
    }
    std::iter::successors(Some(block.element), |&index| {
        source.elements.get(index).and_then(|node| node.parent)
    })
    .find(|&ancestor| {
        tables
            .and_then(|tables| {
                (tables.css_owner(ancestor) == Some(ancestor))
                    .then(|| tables.cell(ancestor))
                    .flatten()
            })
            .or_else(|| {
                source
                    .table_cells
                    .iter()
                    .find_map(|(owner, candidate)| (*owner == ancestor).then_some(*candidate))
            })
            == Some(cell)
    })
}

fn table_cell_count(
    source: &Source,
    key: TableKey,
    tables: Option<&crate::table_layout::TableFlow<'_>>,
) -> usize {
    tables.map_or_else(
        || {
            source
                .table_cells
                .iter()
                .filter_map(|(_, cell)| (cell.table == key).then_some(*cell))
                .collect::<HashSet<_>>()
                .len()
        },
        |tables| {
            tables
                .cells()
                .iter()
                .filter_map(|(_, cell)| (cell.table == key).then_some(*cell))
                .collect::<HashSet<_>>()
                .len()
        },
    )
}

fn image_box_background(
    source: &Source,
    styles: &[Style],
    image: usize,
    host: usize,
) -> Option<u8> {
    std::iter::successors(Some(image), |&index| {
        source.elements.get(index).and_then(|node| node.parent)
    })
    .take_while(|&owner| owner != host)
    .find_map(|owner| {
        styles
            .get(owner)?
            .background
            .filter(|_| styles[owner].flow.painted)
    })
}

fn ruby_box_background(source: &Source, styles: &[Style], ruby: usize, host: usize) -> Option<u8> {
    image_box_background(source, styles, ruby, host)
}

/// A caption is a source-mapped full-width table row in the compact joined
/// table flow. Its `cell` is a stable identity used for image ownership; the
/// nested table painter computes the visual row separately from source order.
#[derive(Clone)]
pub(crate) struct TableCaption {
    pub(crate) element: usize,
    pub(crate) range: Range<usize>,
    pub(crate) bottom: bool,
    pub(crate) cell: Option<Cell>,
    /// Original source identity retained when the layout copy assigns a visual row.
    pub(crate) source_cell: Option<Cell>,
}

/// A child grid stays source mapped inside the host cell range. Its own table
/// plan consumes `range`; `host_cell` places its inline box in the right cell.
#[derive(Clone)]
pub(crate) struct NestedTable {
    pub(crate) table: Box<Table>,
    pub(crate) host_cell: Cell,
    pub(crate) range: Range<usize>,
}

#[derive(Clone)]
pub(crate) struct TableFlowBreak {
    pub(crate) cell: Cell,
    pub(crate) offset: usize,
    pub(crate) previous_block: usize,
    pub(crate) next_block: usize,
}

#[derive(Clone)]
pub(crate) struct InlineTableInlineBlock {
    pub(crate) element: usize,
    pub(crate) row: usize,
    pub(crate) range: Range<usize>,
    pub(crate) cell: Cell,
}

#[derive(Clone)]
pub(crate) struct TableMarker {
    pub(crate) offset: usize,
    pub(crate) element: usize,
    pub(crate) depth: usize,
    pub(crate) label: String,
    pub(crate) cell: Cell,
}

fn inline_blocks_belong_to_css_table_cells(
    host: usize,
    runs: &[StyledText],
    text: &str,
    source: &Source,
    styles: &[Style],
    table: &Table,
) -> bool {
    use crate::book_style::flow::Display;

    let cells: HashSet<_> = table
        .inline_blocks
        .iter()
        .map(|member| member.element)
        .chain(
            table
                .cells
                .iter()
                .filter(|(_, _, cell)| cell.table == table.key)
                .map(|(element, _, _)| *element),
        )
        .collect();
    if cells.is_empty() {
        return false;
    }
    // Every inline-block run in the joined paragraph must belong to one of
    // those synthetic cells. The cell may also contain source-mapped direct
    // row text; inline-blocks inside explicit cells or beside the table in
    // the host paragraph still require the normal-flow fallback.
    for run in runs {
        let mut owner = run.element;
        while owner != host {
            let Some(style) = styles.get(owner) else {
                return false;
            };
            if style.display == Display::InlineBlock {
                let mapped_inline_row = table.inline_blocks.iter().any(|member| {
                    let overlap_start = run.bytes.start.max(member.range.start);
                    let overlap_end = run.bytes.end.min(member.range.end);
                    let boundary_whitespace = overlap_start < overlap_end
                        && text
                            .get(run.bytes.start..overlap_start)
                            .is_some_and(|text| text.chars().all(char::is_whitespace))
                        && text
                            .get(overlap_end..run.bytes.end)
                            .is_some_and(|text| text.chars().all(char::is_whitespace));
                    std::iter::successors(Some(owner), |&index| {
                        source
                            .elements
                            .get(index)
                            .and_then(|element| element.parent)
                    })
                    .any(|ancestor| ancestor == member.element)
                        && boundary_whitespace
                });
                let mapped_explicit_cell = table.cells.iter().any(|(cell_element, range, cell)| {
                    cell.table == table.key
                        && range.start <= run.bytes.start
                        && run.bytes.end <= range.end
                        && std::iter::successors(Some(owner), |&index| {
                            source
                                .elements
                                .get(index)
                                .and_then(|element| element.parent)
                        })
                        .any(|ancestor| ancestor == *cell_element)
                });
                if !mapped_inline_row && !mapped_explicit_cell {
                    return false;
                }
            }
            let Some(parent) = source
                .elements
                .get(owner)
                .and_then(|element| element.parent)
            else {
                return false;
            };
            owner = parent;
        }
    }

    // Empty nested inline-blocks have no styled text run to inspect, so check
    // the complete table subtree as well.
    source.elements.iter().enumerate().all(|(element, _)| {
        if styles[element].display != Display::InlineBlock
            || !std::iter::successors(Some(element), |&index| source.elements[index].parent)
                .any(|ancestor| ancestor == table.element)
        {
            return true;
        }
        std::iter::successors(Some(element), |&index| {
            source.elements.get(index).and_then(|node| node.parent)
        })
        .any(|ancestor| cells.contains(&ancestor))
    })
}

struct InlineTableContent {
    key: TableKey,
    element: usize,
    cells: Vec<(usize, Range<usize>, Cell)>,
    inline_blocks: Vec<(usize, usize, Range<usize>, Cell)>,
}

fn inline_table_root_for_element(
    source: &Source,
    element: usize,
    roots: &HashMap<usize, TableKey>,
) -> Option<(usize, TableKey)> {
    std::iter::successors(Some(element), |&index| {
        source.elements.get(index).and_then(|node| node.parent)
    })
    .find_map(|ancestor| roots.get(&ancestor).copied().map(|key| (ancestor, key)))
}

fn inline_table_element_cell(
    source: &Source,
    element: usize,
    table_flow: &crate::table_layout::TableFlow<'_>,
    roots: &HashMap<usize, TableKey>,
) -> Option<(usize, usize, Cell)> {
    let (root, key) = inline_table_root_for_element(source, element, roots)?;
    let owner = table_flow
        .css_owner(element)
        .or_else(|| table_flow.cell(element).map(|_| element))?;
    let cell = table_flow.cell(owner)?;
    (cell.table == key).then_some((root, owner, cell))
}

/// Preserve outside markers for empty list items inside an inline table. Such
/// items have no source block, so the ordinary joined-block pass cannot attach
/// their marker to a table cell.
fn empty_inline_table_markers(
    source: &Source,
    styles: &[Style],
    flow: &ChapterFlow,
    table_flow: &crate::table_layout::TableFlow<'_>,
    roots: &HashMap<usize, TableKey>,
    table: &Table,
    joined_offset: usize,
) -> Option<Vec<TableMarker>> {
    let group_elements: HashSet<_> = source
        .list_counters
        .iter()
        .map(|group| group.element)
        .collect();
    let source_markers: HashSet<_> = source
        .blocks
        .iter()
        .filter_map(|block| block.list_item.map(|item| item.element))
        .collect();
    let mut output = Vec::new();
    for group in &source.list_counters {
        let children: Vec<_> = group
            .children
            .iter()
            .map(|child| crate::book_style::flow::ListChild {
                element: child.element,
                value: child.value,
            })
            .collect();
        let ordinals =
            crate::book_style::flow::list_ordinals(styles, &children, group.start, group.reversed)
                .ok()?;
        let parent_group = std::iter::successors(
            source
                .elements
                .get(group.element)
                .and_then(|node| node.parent),
            |&element| source.elements.get(element).and_then(|node| node.parent),
        )
        .find(|element| group_elements.contains(element));
        let depth = std::iter::successors(Some(group.element), |&element| {
            source.elements.get(element).and_then(|node| node.parent)
        })
        .filter(|&element| {
            source
                .elements
                .get(element)
                .is_some_and(|node| matches!(node.tag.as_str(), "ol" | "ul"))
        })
        .count();
        for (child, ordinal) in group.children.iter().zip(ordinals) {
            let Some(ordinal) = ordinal else {
                continue;
            };
            let Some(style) = styles.get(child.element) else {
                return None;
            };
            if source_markers.contains(&child.element)
                || style.flow.suppressed
                || !style.display.is_list_item()
                || style.marker_position != crate::list_marker::MarkerPosition::Outside
                || inline_table_root_for_element(source, child.element, roots)
                    .is_none_or(|(root, key)| root != table.element || key != table.key)
            {
                continue;
            }
            let Some(cell) = std::iter::successors(Some(child.element), |&element| {
                source.elements.get(element).and_then(|node| node.parent)
            })
            .find_map(|element| {
                table_flow
                    .cell(element)
                    .filter(|cell| cell.table == table.key)
            }) else {
                continue;
            };
            if table
                .markers
                .iter()
                .any(|marker| marker.element == child.element)
            {
                continue;
            }
            let item = crate::list_marker::ListItem {
                group: group.element,
                parent_group,
                element: child.element,
                depth,
                ordinal,
                first: true,
            };
            let Some(label) = style.marker.label(flow.ordinal(item).unwrap_or(ordinal)) else {
                continue;
            };
            let offset = table
                .cells
                .iter()
                .find_map(|(_, range, owner)| (*owner == cell).then_some(range.start))
                .unwrap_or(joined_offset);
            output.push(TableMarker {
                offset,
                element: child.element,
                depth,
                label,
                cell,
            });
        }
    }
    Some(output)
}

fn inline_table_roots_with_generated_content(
    source: &Source,
    styles: &[Style],
    roots: &HashMap<usize, TableKey>,
) -> HashSet<usize> {
    let mut generated_roots = HashSet::new();
    for (element, style) in styles.iter().enumerate() {
        if style.generated.is_none() {
            continue;
        }
        if let Some(root) = std::iter::successors(Some(element), |&index| {
            source.elements.get(index).and_then(|node| node.parent)
        })
        .find(|ancestor| roots.contains_key(ancestor))
        {
            let structural = matches!(
                styles[element].display,
                crate::book_style::flow::Display::InlineTable
                    | crate::book_style::flow::Display::Table
                    | crate::book_style::flow::Display::TableRowGroup
                    | crate::book_style::flow::Display::TableHeaderGroup
                    | crate::book_style::flow::Display::TableFooterGroup
                    | crate::book_style::flow::Display::TableRow
                    | crate::book_style::flow::Display::TableColumnGroup
                    | crate::book_style::flow::Display::TableColumn
                    | crate::book_style::flow::Display::TableCaption
            );
            if element == root || structural {
                generated_roots.insert(root);
            }
        }
    }
    generated_roots
}

fn generated_host_is_within(source: &Source, host: usize, ancestor: usize) -> bool {
    std::iter::successors(Some(host), |&element| {
        source.elements.get(element).and_then(|node| node.parent)
    })
    .take(MAX_BLOCKS + 1)
    .any(|element| element == ancestor)
}

fn generated_host_cell(
    source: &Source,
    block_index: usize,
    block: &crate::source::Block,
    table_flow: &crate::table_layout::TableFlow<'_>,
    roots: &HashMap<usize, TableKey>,
    root: usize,
    key: TableKey,
    host: usize,
) -> Option<Cell> {
    let mut mapped = None;
    if let Some(spans) = block
        .flow_origins
        .source_text_spans_with_boundaries(&block.text)
    {
        for (text_owner, range) in spans {
            if !generated_host_is_within(source, text_owner, host) {
                continue;
            }
            let Some(cell) = table_flow.css_text_cell(block_index, text_owner, &range) else {
                continue;
            };
            if cell.table != key || mapped.is_some_and(|previous| previous != cell) {
                return None;
            }
            mapped = Some(cell);
        }
    }
    if mapped.is_some() {
        return mapped;
    }
    let (mapped_root, _, cell) = inline_table_element_cell(source, host, table_flow, roots)?;
    (mapped_root == root && cell.table == key).then_some(cell)
}

pub(crate) fn generated_text_cell_owners(
    source: &Source,
    block_index: usize,
    block: &crate::source::Block,
    table_flow: &crate::table_layout::TableFlow<'_>,
    roots: &HashMap<usize, TableKey>,
    root: usize,
    key: TableKey,
    decorated: &generated::Plan<'_>,
) -> HashMap<usize, Option<Cell>> {
    let mut owners = HashMap::new();
    for run in &decorated.typography {
        let Some(host) = run
            .host
            .filter(|&host| generated_host_is_within(source, host, root))
        else {
            continue;
        };
        owners.entry(host).or_insert_with(|| {
            generated_host_cell(
                source,
                block_index,
                block,
                table_flow,
                roots,
                root,
                key,
                host,
            )
        });
    }
    owners
}

fn generated_run_belongs_to_cell(
    run: &Run<'_>,
    owners: &HashMap<usize, Option<Cell>>,
    cell: Cell,
) -> bool {
    run.host
        .and_then(|host| owners.get(&host))
        .is_some_and(|owner| *owner == Some(cell))
}

fn generated_cell_range_covers(
    decorated: &generated::Plan<'_>,
    owners: &HashMap<usize, Option<Cell>>,
    cell: Cell,
    gap: Range<usize>,
) -> bool {
    let mut covered_until = gap.start;
    for run in &decorated.typography {
        let start = gap.start.max(run.bytes.start);
        let end = gap.end.min(run.bytes.end);
        if start >= end {
            continue;
        }
        if start != covered_until || !generated_run_belongs_to_cell(run, owners, cell) {
            return false;
        }
        covered_until = end;
        if covered_until == gap.end {
            return true;
        }
    }
    covered_until == gap.end
}

/// Map a canonical table-cell range into the visible block text and, where
/// generated text has been composed, include only pseudo runs owned by that
/// cell. A generated run from the table, row, or a neighboring cell must not
/// leak into this cell's layout range.
pub(crate) fn inline_table_cell_layout_range(
    source: &Source,
    view: &Projection<'_>,
    decorated: Option<&generated::Plan<'_>>,
    generated_owners: Option<&HashMap<usize, Option<Cell>>>,
    source_range: Range<usize>,
    cell: Cell,
    input_text: &str,
) -> Option<Range<usize>> {
    let Some(layout_spans) = view.layout_spans(source_range.clone()) else {
        return None;
    };
    let mut visible = layout_spans.into_iter();
    let mut range = visible.next()?;
    if range.is_empty() {
        return None;
    }
    // A source range may cross several styled inline runs inside the same
    // table cell. Keep those runs together only when their projected layout
    // bytes are contiguous; a gap can belong to transformed content and
    // still needs the ordinary-flow fallback.
    for span in visible {
        if span.start != range.end || span.is_empty() {
            return None;
        }
        range.end = span.end;
    }
    let visible = range;
    let Some(decorated) = decorated else {
        let valid = visible.end <= input_text.len() && input_text.get(visible.clone()).is_some();

        return valid.then_some(visible);
    };
    let generated_owners = generated_owners?;

    let mut source_cursor = visible.start;
    let mut output = None::<Range<usize>>;
    for (source_part, drawing) in decorated.source_parts() {
        let start = visible.start.max(source_part.start);
        let end = visible.end.min(source_part.end);
        if start >= end {
            continue;
        }
        if start != source_cursor {
            return None;
        }
        let mapped =
            drawing.start + start - source_part.start..drawing.start + end - source_part.start;
        if let Some(current) = &mut output {
            if current.end > mapped.start
                || current.end < mapped.start
                    && !generated_cell_range_covers(
                        decorated,
                        generated_owners,
                        cell,
                        current.end..mapped.start,
                    )
            {
                return None;
            }
            current.end = mapped.end;
        } else {
            output = Some(mapped);
        }
        source_cursor = end;
    }
    if source_cursor != visible.end {
        return None;
    }
    let mut output = output?;

    loop {
        let Some(run) = decorated.typography.iter().find(|run| {
            run.bytes.end == output.start
                && generated_run_belongs_to_cell(run, generated_owners, cell)
        }) else {
            break;
        };
        output.start = run.bytes.start;
    }
    loop {
        let Some(run) = decorated.typography.iter().find(|run| {
            run.bytes.start == output.end
                && generated_run_belongs_to_cell(run, generated_owners, cell)
        }) else {
            break;
        };
        output.end = run.bytes.end;
    }

    (output.end <= decorated.text.text.len() && decorated.text.text.get(output.clone()).is_some())
        .then_some(output)
}

/// Map text and in-flow objects owned by CSS table cells inside one host block.
/// This bounded path requires complete source attribution; table/row pseudo
/// content, outside list markers, media without a text-bearing cell, ambiguous
/// spans, and multiple tables keep the normal flow fallback. Cell-owned
/// generated text is mapped later by `join`. Inside list markers are inserted
/// outside canonical source ranges.
fn inline_table_content(
    source: &Source,
    block_index: usize,
    block: &crate::source::Block,
    styles: &[Style],
    table_flow: &crate::table_layout::TableFlow<'_>,
    roots: &HashMap<usize, TableKey>,
    generated_roots: &HashSet<usize>,
) -> Option<InlineTableContent> {
    if block.text.is_empty() {
        if block.images.is_empty()
            || block.list_item.is_some_and(|item| {
                styles.get(item.element).is_none_or(|style| {
                    style.marker_position == crate::list_marker::MarkerPosition::Outside
                })
            })
        {
            return None;
        }
        let (root, owner, cell) =
            inline_table_element_cell(source, block.images.first()?.element, table_flow, roots)?;
        if block.images.iter().any(|image| {
            image.offset != 0
                || inline_table_element_cell(source, image.element, table_flow, roots).is_none_or(
                    |(image_root, image_owner, image_cell)| {
                        image_root != root || image_owner != owner || image_cell != cell
                    },
                )
        }) {
            return None;
        }
        return Some(InlineTableContent {
            key: cell.table,
            element: root,
            cells: vec![(owner, 0..0, cell)],
            inline_blocks: Vec::new(),
        });
    }
    if block.list_item.is_some_and(|item| {
        styles.get(item.element).is_none_or(|style| {
            style.marker_position == crate::list_marker::MarkerPosition::Outside
        })
    }) {
        return None;
    }
    let Some(spans) = block
        .flow_origins
        .source_text_spans_with_boundaries(&block.text)
    else {
        return None;
    };
    if spans.is_empty() {
        return None;
    }
    let mut cursor = 0;
    let mut key = None;
    let mut table_element = None;
    let mut cells = Vec::<(usize, Range<usize>, Cell)>::new();
    let mut inline_blocks = Vec::<(usize, usize, Range<usize>, Cell)>::new();
    for (text_owner, mut range) in spans {
        if range.start < cursor {
            let overlap_end = range.end.min(cursor);
            let duplicate = block.text.get(range.start..overlap_end)?;
            if !duplicate.chars().all(char::is_whitespace) {
                return None;
            }
            range.start = overlap_end;
        }
        if range.start == range.end {
            continue;
        }
        if range.start != cursor || range.end <= range.start {
            return None;
        }
        cursor = range.end;
        let table_root = inline_table_root_for_element(source, text_owner, roots);
        let text_cell = table_flow
            .css_text_cell(block_index, text_owner, &range)
            .map(|cell| (text_owner, cell));
        let owner_cell = if text_cell.is_some() {
            text_cell
        } else if table_flow.is_css_text_owner(text_owner) {
            let span_text = block.text.get(range.clone())?;
            if span_text.chars().all(char::is_whitespace) {
                continue;
            }

            return None;
        } else {
            inline_table_element_cell(source, text_owner, table_flow, roots)
                .map(|(_, owner, cell)| (owner, cell))
        };
        match (table_root, owner_cell) {
            (Some((root, table_key)), Some((cell_element, cell))) if cell.table == table_key => {
                if generated_roots.contains(&root) {
                    return None;
                }
                if key.is_some_and(|previous| previous != table_key)
                    || table_element.is_some_and(|previous| previous != root)
                {
                    return None;
                }
                key = Some(table_key);
                table_element = Some(root);
                if cell.anonymous
                    && let Some(row) = std::iter::successors(Some(text_owner), |&owner| {
                        source.elements.get(owner).and_then(|node| node.parent)
                    })
                    .find(|&owner| {
                        styles[owner].display == crate::book_style::flow::Display::TableRow
                    })
                    && let Some(member) = direct_child_under(source, text_owner, row)
                    && styles[member].display == crate::book_style::flow::Display::InlineBlock
                {
                    if let Some((previous_member, previous_row, previous_range, previous_cell)) =
                        inline_blocks.last_mut()
                        && *previous_member == member
                        && *previous_row == row
                        && *previous_cell == cell
                        && previous_range.end == range.start
                    {
                        previous_range.end = range.end;
                    } else {
                        inline_blocks.push((member, row, range.clone(), cell));
                    }
                } else {
                    // Explicit cells may span several inline-block children.
                    // Their source text runs are split into member ranges below.
                }
                if cells
                    .last()
                    .is_some_and(|(_, _, previous_cell)| *previous_cell == cell)
                {
                    let (_, previous, _) = cells.last_mut()?;
                    let whitespace = block.text.get(previous.end..range.start)?;
                    if previous.end > range.start || !whitespace.chars().all(char::is_whitespace) {
                        return None;
                    }
                    previous.end = range.end;
                } else {
                    if cells.iter().any(|(_, _, previous)| *previous == cell) {
                        return None;
                    }
                    cells.push((cell_element, range, cell));
                }
            }
            (Some(_), None) => {
                // Table/row containers can contribute collapsed whitespace
                // between cells without owning a cell themselves. It carries
                // no visible source content and should not disable the joined
                // inline-table layout.
                if !block.text.get(range)?.chars().all(char::is_whitespace) {
                    return None;
                }
            }
            (Some(_), Some(_)) => return None,
            (None, Some(_)) => return None,
            (None, None) => (),
        }
    }
    if cursor != block.text.len() {
        return None;
    }
    let key = key?;
    let element = table_element?;

    for (cell_element, range, cell) in &cells {
        if cell.anonymous {
            continue;
        }
        if let Some(members) = explicit_cell_inline_block_members(
            source,
            styles,
            &block.styled_text,
            range,
            *cell_element,
        ) {
            inline_blocks.extend(
                members
                    .into_iter()
                    .map(|(member, row, range)| (member, row, range, *cell)),
            );
        }
    }

    for image in &block.images {
        let Some((root, _, cell)) =
            inline_table_element_cell(source, image.element, table_flow, roots)
        else {
            return None;
        };
        if root != element
            || !cells.iter().any(|(_, range, candidate)| {
                *candidate == cell && range.start <= image.offset && image.offset <= range.end
            })
        {
            return None;
        }
    }
    for annotation in &block.ruby {
        let Some((root, _, cell)) =
            inline_table_element_cell(source, annotation.element, table_flow, roots)
        else {
            return None;
        };
        if root != element
            || !cells.iter().any(|(_, range, candidate)| {
                *candidate == cell
                    && range.start <= annotation.bytes.start
                    && annotation.bytes.end <= range.end
            })
        {
            return None;
        }
    }
    Some(InlineTableContent {
        key,
        element,
        cells,
        inline_blocks,
    })
}

fn explicit_cell_inline_block_members(
    source: &Source,
    styles: &[Style],
    runs: &[StyledText],
    range: &Range<usize>,
    cell_element: usize,
) -> Option<Vec<(usize, usize, Range<usize>)>> {
    use crate::book_style::flow::Display;

    let member_for_owner = |text_owner: usize| {
        let mut current = Some(text_owner);
        let mut member = None;
        while let Some(element) = current {
            if element == cell_element {
                break;
            }
            if styles.get(element)?.display == Display::InlineBlock {
                if member.replace(element).is_some() {
                    return None;
                }
            }
            current = source.elements.get(element)?.parent;
        }
        if current != Some(cell_element) {
            return None;
        }
        Some(member?)
    };

    let row_for_member = |member: usize| {
        std::iter::successors(source.elements.get(member)?.parent, |&element| {
            source.elements.get(element).and_then(|node| node.parent)
        })
        .find(|&element| styles[element].display == Display::TableRow)
        .or_else(|| {
            source
                .elements
                .get(cell_element)
                .and_then(|node| node.parent)
        })
    };

    let mut members = Vec::<(usize, usize, Range<usize>)>::new();
    for run in runs
        .iter()
        .filter(|run| run.bytes.start < range.end && range.start < run.bytes.end)
    {
        let start = range.start.max(run.bytes.start);
        let end = range.end.min(run.bytes.end);
        let Some(member) = member_for_owner(run.element) else {
            continue;
        };
        let row = row_for_member(member)?;
        if let Some((previous_member, previous_row, previous_range)) = members.last_mut()
            && *previous_member == member
            && *previous_row == row
            && previous_range.end == start
        {
            previous_range.end = end;
        } else {
            members.push((member, row, start..end));
        }
    }
    (!members.is_empty()).then_some(members)
}

pub(crate) struct JoinedNote {
    pub(crate) text: String,
    pub(crate) pieces: Vec<Piece>,
    /// Canonical DOM text-node boundaries projected into `text` offsets.
    /// None means a source transform could not be mapped exactly.
    pub(crate) source_text_node_ranges: Option<Vec<Range<usize>>>,
    decorations: Vec<Range<usize>>,
}

pub(crate) struct Piece {
    pub(crate) block: usize,
    pub(crate) joined: Range<usize>,
    visible_start: usize,
    projected: Option<Arc<OwnedProjection>>,
}

pub(super) fn plan<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    targets: &Targets,
    note_tables: &HashMap<TableKey, usize>,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    let owners: Vec<_> = source
        .blocks
        .iter()
        .map(|block| targets.inline_part(source, block.element))
        .collect();
    let mut fragments = BTreeMap::new();
    let mut start = 0;
    for group in owners.chunk_by(|left, right| left == right) {
        let end = start + group.len();
        if let Some(element) = group[0]
            && group.len() <= MAX_BLOCKS
        {
            let marker = source.blocks[start..end]
                .iter()
                .filter_map(|block| block.list_item)
                .find(|item| item.element == element)
                .and_then(|item| styles[element].marker.label(flow.ordinal(item)?));
            if (group.len() > 1 || marker.is_some())
                && let Some(fragment) = join(
                    source,
                    styles,
                    flow,
                    start..end,
                    element,
                    marker,
                    note_tables,
                    None,
                    None,
                    None,
                    None,
                    true,
                    false,
                    false,
                    false,
                    false,
                    false,
                    crate::book_style::WritingMode::Horizontal,
                )?
            {
                fragments.insert(start, fragment);
            }
        }
        start = end;
    }
    Ok(fragments)
}

/// Compose a bounded float's text and simple inline images into one
/// source-mapped layout input. The renderer adds its normal inter-block gap at
/// each boundary.
pub(crate) fn float_contents<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    plan: &crate::float_layout::Plan,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    let mut fragments = BTreeMap::new();
    let no_tables = HashMap::new();
    let mut total_images = 0usize;
    let mut total_ruby = 0usize;
    let mut total_ruby_bytes = 0usize;
    for (start, spec) in plan.floats.iter().enumerate().filter_map(|(start, spec)| {
        let spec = (*spec)?;
        (spec.content_end > start + 1).then_some((start, spec))
    }) {
        let Some(fragment) = join(
            source,
            styles,
            flow,
            start..spec.content_end,
            spec.owner,
            None,
            &no_tables,
            None,
            None,
            None,
            None,
            false,
            false,
            true,
            true,
            true,
            true,
            crate::book_style::WritingMode::Horizontal,
        )?
        else {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        };
        let Some(next_total) = total_images.checked_add(fragment.images.len()) else {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        };
        total_images = next_total;
        let Some(next_ruby) = total_ruby.checked_add(fragment.ruby.len()) else {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        };
        total_ruby = next_ruby;
        let Some(fragment_ruby_bytes) = fragment.ruby.iter().try_fold(0usize, |total, ruby| {
            total.checked_add(ruby.annotation.len())
        }) else {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        };
        let Some(next_ruby_bytes) = total_ruby_bytes.checked_add(fragment_ruby_bytes) else {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        };
        total_ruby_bytes = next_ruby_bytes;
        if fragment.end_index != spec.content_end
            || fragment.images.len() > crate::float_layout::MAX_FLOAT_CONTENT_IMAGES
            || total_images > crate::float_layout::MAX_FLOAT_CONTENT_IMAGES_TOTAL
            || fragment.ruby.len() > crate::float_layout::MAX_FLOAT_CONTENT_RUBY
            || total_ruby > crate::float_layout::MAX_FLOAT_CONTENT_RUBY
            || total_ruby_bytes > crate::float_layout::MAX_FLOAT_CONTENT_RUBY_BYTES
            || fragment.table.is_some()
            || fragment.block_breaks.is_empty()
            || fragment.block_breaks.len() != fragment.block_break_slots.len()
        {
            return Err(Box::new(crate::float_layout::TooManyFloats));
        }
        fragments.insert(start, fragment);
    }
    Ok(fragments)
}

/// Join a computed run-in block with the next sibling text block. The next
/// block supplies paragraph geometry, while the joined runs retain the run-in
/// title's source styling and source-location mapping.
pub(super) fn run_ins<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    run_ins_for_mode(
        source,
        styles,
        flow,
        existing,
        crate::book_style::WritingMode::Horizontal,
    )
}

pub(crate) fn vertical_run_ins<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    run_ins_for_mode(
        source,
        styles,
        flow,
        existing,
        crate::book_style::WritingMode::VerticalRl,
    )
}

fn run_ins_for_mode<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
    writing_mode: crate::book_style::WritingMode,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    let mut fragments = BTreeMap::new();
    if source.blocks.len() < 2
        || !styles
            .iter()
            .any(|style| style.display == crate::book_style::flow::Display::RunIn)
    {
        return Ok(fragments);
    }
    let mut occupied = vec![false; source.blocks.len()];
    for (&start, fragment) in existing {
        for used in occupied.iter_mut().take(fragment.end_index).skip(start) {
            *used = true;
        }
    }
    let no_tables = HashMap::new();
    for index in 0..source.blocks.len() - 1 {
        let first = &source.blocks[index];
        let next = &source.blocks[index + 1];
        let mut element = Some(first.element);
        let run_in_host = std::iter::from_fn(|| {
            let current = element?;
            element = source.elements.get(current).and_then(|node| node.parent);
            Some(current)
        })
        .find(|&current| {
            styles
                .get(current)
                .is_some_and(|style| style.display == crate::book_style::flow::Display::RunIn)
        });
        let Some(host) = run_in_host else {
            continue;
        };
        // CRE only makes a run-in the first inline content of a following
        // block-level box. Inline siblings stay separate. Limit joining to
        // block roles the paragraph compositor can represent.
        if !matches!(
            styles[next.element].display,
            crate::book_style::flow::Display::Block
                | crate::book_style::flow::Display::ListItem
                | crate::book_style::flow::Display::LegacyListItem
        ) {
            continue;
        }
        if first.table_cell.is_some()
            || next.table_cell.is_some()
            || occupied[index]
            || occupied[index + 1]
            || styles[host].writing_mode != writing_mode
            || styles[next.element].writing_mode != writing_mode
            || source.elements.get(host).and_then(|node| node.parent)
                != source
                    .elements
                    .get(next.element)
                    .and_then(|node| node.parent)
        {
            continue;
        }
        let fragment = join(
            source,
            styles,
            flow,
            index..index + 2,
            next.element,
            None,
            &no_tables,
            None,
            None,
            None,
            None,
            true,
            true,
            false,
            false,
            false,
            false,
            writing_mode,
        )?;
        if let Some(fragment) = fragment {
            fragments.insert(index, fragment);
            occupied[index] = true;
            occupied[index + 1] = true;
        }
    }
    Ok(fragments)
}

/// Compose consecutive sibling blocks whose native block display was changed
/// to inline, including blocks under plain inline wrapper ancestors. The block
/// container supplies paragraph geometry; canonical blocks remain separate
/// source pieces for anchors and selection.
pub(crate) fn inline_display_runs<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    inline_display_runs_for_mode(
        source,
        styles,
        flow,
        existing,
        crate::book_style::WritingMode::Horizontal,
    )
}

pub(crate) fn vertical_inline_display_runs<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    inline_display_runs_for_mode(
        source,
        styles,
        flow,
        existing,
        crate::book_style::WritingMode::VerticalRl,
    )
}

fn inline_display_container(
    source: &Source,
    styles: &[Style],
    block: &crate::source::Block,
    writing_mode: crate::book_style::WritingMode,
) -> Option<usize> {
    use crate::book_style::flow::Display;

    if block.table_cell.is_some() {
        return None;
    }
    let owner = source.elements.get(block.element)?;
    if styles.get(block.element)?.flow.suppressed
        || styles.get(block.element)?.writing_mode != writing_mode
        || !(styles[block.element].display == Display::Inline || owner.anonymous)
    {
        return None;
    }
    let mut ancestor = owner.tree_parent;
    while let Some(element) = ancestor {
        let node = source.elements.get(element)?;
        let style = styles.get(element)?;
        if style.flow.suppressed || style.writing_mode != writing_mode {
            return None;
        }
        match style.display {
            Display::Block | Display::ListItem | Display::LegacyListItem => {
                return Some(element);
            }
            Display::Inline | Display::RunIn => {
                let unsupported_geometry = style.image_height.is_some()
                    || style.min_height.is_some()
                    || style.float_side.is_some()
                    || style.clear != crate::float_layout::Clear::default();
                // Inline box decoration is carried by source-mapped spans in
                // the joined compositor. Floats and fixed-height objects still
                // need their independent placement path.
                if unsupported_geometry {
                    return None;
                }
                ancestor = node.tree_parent;
            }
            _ => return None,
        }
    }
    None
}

fn inline_display_runs_for_mode<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    existing: &BTreeMap<usize, Fragment<'a>>,
    writing_mode: crate::book_style::WritingMode,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    use crate::book_style::flow::Display;

    let mut fragments = BTreeMap::new();
    if source.blocks.len() < 2 {
        return Ok(fragments);
    }
    let mut occupied = vec![false; source.blocks.len()];
    for (&start, fragment) in existing {
        occupied
            .iter_mut()
            .take(fragment.end_index)
            .skip(start)
            .for_each(|used| *used = true);
    }
    let mut start = 0;
    while start < source.blocks.len() {
        let Some(host) =
            inline_display_container(source, styles, &source.blocks[start], writing_mode)
        else {
            start += 1;
            continue;
        };
        let mut end = start + 1;
        while end < source.blocks.len()
            && !occupied[end]
            && inline_display_container(source, styles, &source.blocks[end], writing_mode)
                == Some(host)
        {
            end += 1;
        }
        if occupied[start] {
            start = end;
            continue;
        }
        let demoted_block = source.blocks[start..end].iter().any(|block| {
            let Some(node) = source.elements.get(block.element) else {
                return false;
            };
            let native = Display::native(&node.tag);
            styles[block.element].display == Display::Inline
                && matches!(
                    native,
                    Display::Block | Display::ListItem | Display::LegacyListItem
                )
        });
        let marker = source.blocks[start..end]
            .iter()
            .filter_map(|block| block.list_item)
            .find(|item| item.element == host)
            .and_then(|item| styles[host].marker.label(flow.ordinal(item)?));
        if demoted_block && end - start <= MAX_BLOCKS && (end - start > 1 || marker.is_some()) {
            let fragment = join(
                source,
                styles,
                flow,
                start..end,
                host,
                marker,
                &HashMap::new(),
                None,
                None,
                None,
                None,
                false,
                false,
                false,
                true,
                true,
                false,
                writing_mode,
            )?;
            if let Some(fragment) = fragment {
                occupied
                    .iter_mut()
                    .take(fragment.end_index)
                    .skip(start)
                    .for_each(|used| *used = true);
                fragments.insert(start, fragment);
            }
        }
        start = end;
    }
    Ok(fragments)
}

/// Keep a bounded native or reconstructed table with
/// `display:inline-table` in the surrounding inline paragraph. Cell text is
/// projected through the original source blocks; the compact inline painter
/// owns its visual placement and baseline.
pub(crate) fn inline_table_runs<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    table_flow: &crate::table_layout::TableFlow<'_>,
    existing: &BTreeMap<usize, Fragment<'a>>,
    publisher_boxes: Option<&[crate::publisher_padding::BoxArea]>,
    width: u32,
    settings: Settings,
) -> crate::Result<BTreeMap<usize, Fragment<'a>>> {
    use crate::book_style::flow::Display;

    let mut all_roots = HashMap::<TableKey, usize>::new();
    for &(element, cell) in table_flow.cells() {
        if let Some(root) = table_root_element(source, element, cell.table) {
            all_roots.insert(cell.table, root);
        }
    }
    let mut roots = HashMap::<TableKey, usize>::new();
    for &(_, cell) in table_flow.cells() {
        let root = all_roots.get(&cell.table).copied();
        if let Some(root) = root
            && styles[root].display == Display::InlineTable
            && inline_table_root_fits(&styles[root], width, settings)
        {
            roots.insert(cell.table, root);
        }
    }
    let roots_by_element: HashMap<_, _> = roots
        .iter()
        .map(|(&key, &element)| (element, key))
        .collect();
    let generated_roots =
        inline_table_roots_with_generated_content(source, styles, &roots_by_element);
    let mut tables = HashMap::<TableKey, (usize, Vec<(usize, Cell)>)>::new();
    for (index, block) in source.blocks.iter().enumerate() {
        let direct_cell = table_flow.block_cell(block);
        let inline = direct_cell
            .is_none()
            .then(|| {
                inline_table_content(
                    source,
                    index,
                    block,
                    styles,
                    table_flow,
                    &roots_by_element,
                    &generated_roots,
                )
            })
            .flatten();

        let Some((descendant_key, descendant_cell)) =
            direct_cell.map(|cell| (cell.table, cell)).or_else(|| {
                inline.as_ref().and_then(|inline| {
                    let (_, _, cell) = inline.cells.first()?;
                    Some((inline.key, *cell))
                })
            })
        else {
            continue;
        };
        for (&key, &root) in &roots {
            let representative_cell = if key == descendant_key {
                Some(descendant_cell)
            } else {
                table_path_to_primary(table_flow, source, descendant_key, key)
                    .and_then(|path| path.first().map(|(_, host_cell, _)| *host_cell))
            };
            let Some(representative_cell) = representative_cell else {
                continue;
            };
            let entry = tables.entry(key).or_insert_with(|| (root, Vec::new()));
            if entry.0 == root {
                entry.1.push((index, representative_cell));
            }
        }
    }

    let mut fragments = BTreeMap::new();
    let mut occupied_fragments = vec![false; source.blocks.len()];
    for (&start, fragment) in existing {
        occupied_fragments
            .iter_mut()
            .take(fragment.end_index)
            .skip(start)
            .for_each(|used| *used = true);
    }
    let mut table_runs: Vec<_> = tables.into_iter().collect();
    // The outer inline table can join source blocks from nested table cells
    // into one host fragment. Visit it before child tables so fragment
    // occupancy is deterministic and the child run cannot claim those blocks
    // first.
    table_runs.sort_by_key(|(key, (root, _))| {
        let mut depth = 0usize;
        let mut nested = *key;
        while let Some((_, host_cell)) = table_flow.parent_cell_for_table(source, nested) {
            depth += 1;
            nested = host_cell.table;
        }
        (depth, *root)
    });
    for (key, (root, cells)) in table_runs {
        if cells.is_empty() || cells.len() > MAX_BLOCKS {
            continue;
        }
        let mut structural_cells: Vec<_> = table_flow
            .cells()
            .iter()
            .filter(|(_, cell)| cell.table == key)
            .map(|&(element, cell)| (element, cell))
            .collect();
        structural_cells.sort_unstable_by_key(|(_, cell)| (cell.row, cell.column));
        let grid_cells: Vec<_> = structural_cells
            .iter()
            .map(|&(element, cell)| (element, element, cell))
            .collect();
        if grid_cells.len() > 64 {
            continue;
        }
        let explicit_tracks = matches!(
            key,
            TableKey::Css(css_root) if table_flow.css_column_styles(css_root).is_some()
        ) || structural_cells
            .iter()
            .any(|(_, cell)| cell.has_column_tracks());
        let inline_tracks = explicit_tracks
            .then(|| {
                publisher_boxes
                    .and_then(|boxes| boxes.get(root))
                    .and_then(|area| area.inline_tracks)
                    .or_else(|| {
                        if !structural_cells
                            .iter()
                            .any(|(_, cell)| cell.has_column_tracks())
                        {
                            return None;
                        }
                        inline_tracks_from_native_cells(
                            &structural_cells,
                            usize::from(structural_cells.first()?.1.columns),
                            publisher_boxes
                                .and_then(|boxes| boxes.get(root))
                                .map_or(width, |area| area.width),
                        )
                    })
            })
            .flatten();
        if explicit_tracks && inline_tracks.is_none() {
            continue;
        }
        // The compact painter supports bounded 1–64 row/column grids. Structural
        // cells retain their real coordinates, including empty slots and cells
        // with no text block; unsupported spans still use regular table flow.
        let Some((_, first_cell)) = structural_cells.first() else {
            continue;
        };
        let columns = usize::from(first_cell.columns);
        let first_row = structural_cells
            .iter()
            .map(|(_, cell)| cell.row)
            .min()
            .unwrap_or(0);
        let rows = structural_cells
            .iter()
            .map(|(_, cell)| cell.after_row)
            .max()
            .unwrap_or(0);
        if !(1..=crate::table_layout::MAX_COLUMNS).contains(&columns)
            || !(1..=super::MAX_INLINE_TABLE_ROWS).contains(&rows)
            || first_row != 0
        {
            continue;
        }
        let mut occupied_grid = vec![false; rows * columns];
        let mut previous = None;
        let mut unsupported = false;
        for (_, _, cell) in &grid_cells {
            let row = usize::from(cell.row);
            let column = usize::from(cell.column);
            let span = usize::from(cell.span);
            if cell.after_row <= row
                || cell.after_row > rows
                || span == 0
                || column + span > columns
                || usize::from(cell.columns) != columns
                || previous.is_some_and(|(old_row, old_column)| {
                    row < old_row || (row == old_row && column <= old_column)
                })
            {
                unsupported = true;
                break;
            }
            previous = Some((row, column));
            for occupied_row in row..cell.after_row {
                for slot in &mut occupied_grid
                    [occupied_row * columns + column..occupied_row * columns + column + span]
                {
                    if *slot {
                        unsupported = true;
                        break;
                    }
                    *slot = true;
                }
                if unsupported {
                    break;
                }
            }
            if unsupported {
                break;
            }
        }
        if unsupported {
            continue;
        }
        let first = cells.first().unwrap().0;
        let last = cells.last().unwrap().0;
        if cells.iter().map(|(index, _)| *index).ne(first..=last) {
            continue;
        }
        let parent = source.elements[root].tree_parent;
        let mut start = first;
        let mut end = last + 1;
        if let Some(parent) = parent {
            let (previous_sibling, following_sibling) =
                adjacent_layout_siblings(source, parent, root);
            if start > 0
                && table_flow.block_cell(&source.blocks[start - 1]).is_none()
                && (source.elements[source.blocks[start - 1].element].anonymous
                    || styles[source.blocks[start - 1].element].display == Display::Inline)
                && previous_sibling.is_some_and(|sibling| {
                    layout_child_under(source, source.blocks[start - 1].element, parent)
                        == Some(sibling)
                })
            {
                start -= 1;
            }
            if end < source.blocks.len()
                && table_flow.block_cell(&source.blocks[end]).is_none()
                && (source.elements[source.blocks[end].element].anonymous
                    || styles[source.blocks[end].element].display == Display::Inline)
                && following_sibling.is_some_and(|sibling| {
                    layout_child_under(source, source.blocks[end].element, parent) == Some(sibling)
                })
            {
                end += 1;
            }
        }
        if end - start > MAX_BLOCKS || occupied_fragments[start..end].iter().any(|used| *used) {
            continue;
        }
        let Some(parent) = parent else {
            continue;
        };
        let mut roots = HashMap::new();
        roots.insert(key, root);
        for (&nested_key, &nested_root) in &all_roots {
            if nested_key != key && table_is_nested_in(table_flow, source, nested_key, key) {
                roots.insert(nested_key, nested_root);
            }
        }
        let joined_fragment = join(
            source,
            styles,
            flow,
            start..end,
            parent,
            None,
            &roots,
            Some(key),
            Some(table_flow),
            inline_tracks,
            Some(&generated_roots),
            true,
            false,
            false,
            false,
            true,
            false,
            crate::book_style::WritingMode::Horizontal,
        )?;
        if let Some(fragment) = joined_fragment {
            for used in occupied_fragments.iter_mut().take(end).skip(start) {
                *used = true;
            }
            fragments.insert(start, fragment);
        }
    }
    Ok(fragments)
}

fn inline_tracks_from_native_cells(
    cells: &[(usize, Cell)],
    columns: usize,
    width: u32,
) -> Option<crate::publisher_padding::InlineTracks> {
    if !(1..=crate::table_layout::MAX_COLUMNS).contains(&columns) || width == 0 {
        return None;
    }
    let mut tracks = crate::publisher_padding::InlineTracks {
        columns,
        widths: [0; crate::table_layout::MAX_COLUMNS],
    };
    let mut seen = [false; crate::table_layout::MAX_COLUMNS];
    for (_, cell) in cells {
        if !cell.has_column_tracks() || cell.span != 1 {
            return None;
        }
        let logical = usize::from(cell.column);
        let visual = if cell.rtl {
            columns - logical - 1
        } else {
            logical
        };
        if visual >= columns {
            return None;
        }
        let track_width = cell.bounds(width, 0).1;
        if seen[visual] && tracks.widths[visual].abs_diff(track_width) > 1 {
            return None;
        }
        tracks.widths[visual] = track_width;
        seen[visual] = true;
    }
    seen[..columns]
        .iter()
        .all(|&present| present)
        .then_some(tracks)
}

fn inline_table_root_fits(style: &Style, width: u32, settings: Settings) -> bool {
    use crate::book_style::ImageLength;

    let requested_width_fits = match style.image_width {
        Some(ImageLength::FitContent) => false,
        Some(requested) if !matches!(requested, ImageLength::Auto) => {
            requested.css_length().is_some_and(|length| {
                length.box_pixels_with_settings(width, &settings) <= width as f32
            })
        }
        _ => true,
    };
    style.writing_mode == crate::book_style::WritingMode::Horizontal
        && style.image_align == parley::VerticalAlign::BASELINE
        && requested_width_fits
        && style.image_height.is_none()
        && style.image_min_width.is_none()
        && style.image_max_width.is_none()
        && style.image_max_height.is_none()
        && style.min_width.is_none()
        && style.min_height.is_none()
}

fn direct_child_under(source: &Source, mut element: usize, parent: usize) -> Option<usize> {
    while source.elements.get(element)?.parent != Some(parent) {
        element = source.elements.get(element)?.parent?;
    }
    Some(element)
}

fn layout_child_under(source: &Source, mut element: usize, parent: usize) -> Option<usize> {
    while source.elements.get(element)?.tree_parent != Some(parent) {
        element = source.elements.get(element)?.tree_parent?;
    }
    Some(element)
}

fn caption_owner_for_block(source: &Source, styles: &[Style], element: usize) -> Option<usize> {
    let is_caption = |owner: usize| {
        styles
            .get(owner)
            .is_some_and(|style| style.display == crate::book_style::flow::Display::TableCaption)
            || source
                .elements
                .get(owner)
                .is_some_and(|node| node.tag == "caption")
    };
    let mut ancestor = Some(element);
    while let Some(owner) = ancestor {
        if is_caption(owner) {
            return Some(owner);
        }
        ancestor = source.elements.get(owner).and_then(|node| node.parent);
    }

    // Some repaired EPUB trees put a transparent block wrapper between a
    // caption and its text block. The CSS-parent chain skips that wrapper, so
    // look for the nearest caption descendant in the normalized tree as well.
    let tree_depth = |mut descendant: usize, ancestor: usize| {
        let mut depth = 0usize;
        while descendant != ancestor {
            descendant = source.elements.get(descendant)?.tree_parent?;
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    };
    source
        .elements
        .iter()
        .enumerate()
        .filter(|(owner, _)| is_caption(*owner))
        .filter_map(|(owner, node)| {
            let depth = tree_depth(owner, element)?;
            let block_range = &source.elements.get(element)?.raw_range;
            let overlaps =
                node.raw_range.start <= block_range.end && block_range.start <= node.raw_range.end;
            overlaps.then_some((depth, owner))
        })
        .min_by_key(|(depth, owner)| (*depth, source.elements[*owner].raw_range.len()))
        .map(|(_, owner)| owner)
}

fn adjacent_layout_siblings(
    source: &Source,
    parent: usize,
    element: usize,
) -> (Option<usize>, Option<usize>) {
    let root = &source.elements[element];
    let previous = source
        .elements
        .iter()
        .enumerate()
        .filter(|(_, child)| {
            child.tree_parent == Some(parent)
                && !child.selector_only
                && child.raw_range.end <= root.raw_range.start
        })
        .max_by_key(|(_, child)| child.raw_range.end)
        .map(|(index, _)| index);
    let next = source
        .elements
        .iter()
        .enumerate()
        .filter(|(_, child)| {
            child.tree_parent == Some(parent)
                && !child.selector_only
                && child.raw_range.start >= root.raw_range.end
        })
        .min_by_key(|(_, child)| child.raw_range.start)
        .map(|(index, _)| index);
    (previous, next)
}

fn append_table_cell(
    table: &mut Table,
    element: usize,
    range: Range<usize>,
    cell: Cell,
) -> Option<()> {
    if let Some((previous_element, previous_range, previous_cell)) = table.cells.last_mut()
        && *previous_cell == cell
    {
        if *previous_element != element || previous_range.end > range.start {
            return None;
        }
        previous_range.end = range.end;
        return Some(());
    }
    if table.cells.len() >= 64 || table.cells.iter().any(|(_, _, old)| *old == cell) {
        return None;
    }
    table.cells.push((element, range, cell));
    Some(())
}

fn ensure_nested_table<'a>(
    parent: &'a mut Table,
    key: TableKey,
    root: usize,
    host_cell: Cell,
    row_sources: Option<Vec<crate::table_layout::TableRowSource>>,
    range: Range<usize>,
) -> &'a mut Table {
    let index = parent
        .children
        .iter()
        .position(|child| child.table.key == key && child.host_cell == host_cell)
        .unwrap_or_else(|| {
            parent.children.push(NestedTable {
                table: Box::new(Table {
                    key,
                    element: root,
                    row_sources,
                    inline_tracks: None,
                    cells: Vec::new(),
                    inline_blocks: Vec::new(),
                    markers: Vec::new(),
                    flow_breaks: Vec::new(),
                    children: Vec::new(),
                    captions: Vec::new(),
                }),
                host_cell,
                range: range.clone(),
            });
            parent.children.len() - 1
        });
    let child = &mut parent.children[index];
    child.range.start = child.range.start.min(range.start);
    child.range.end = child.range.end.max(range.end);
    &mut child.table
}

fn join<'a>(
    source: &'a Source,
    styles: &'a [Style],
    flow: &'a ChapterFlow,
    indices: Range<usize>,
    element: usize,
    mut marker: Option<String>,
    note_tables: &HashMap<TableKey, usize>,
    primary_table: Option<TableKey>,
    table_flow: Option<&crate::table_layout::TableFlow<'_>>,
    inline_tracks: Option<crate::publisher_padding::InlineTracks>,
    inline_table_generated_roots: Option<&HashSet<usize>>,
    space_between_blocks: bool,
    lock_inter_block_space: bool,
    hard_breaks_between_blocks: bool,
    include_wrapper_backgrounds: bool,
    include_ancestor_generated: bool,
    allow_auto_rtl_paragraphs: bool,
    writing_mode: crate::book_style::WritingMode,
) -> crate::Result<Option<Fragment<'a>>> {
    macro_rules! reject_none {
        () => {{
            return Ok(None);
        }};
    }
    let end_index = indices.end;
    let source_start = indices.start;
    let roots_by_element: HashMap<_, _> = note_tables
        .iter()
        .map(|(&key, &element)| (element, key))
        .collect();
    let row_sources_for = |key| match (key, table_flow) {
        (TableKey::Css(root), Some(tables)) => {
            tables.css_row_sources(root).map(|sources| sources.to_vec())
        }
        _ => None,
    };
    let empty_generated_roots = HashSet::new();
    let generated_roots = inline_table_generated_roots.unwrap_or(&empty_generated_roots);
    if styles[source.blocks[indices.start].element].flow.suppressed {
        reject_none!();
    }
    let mut joined = JoinedNote {
        text: String::new(),
        pieces: Vec::new(),
        source_text_node_ranges: Some(Vec::new()),
        decorations: Vec::new(),
    };
    let mut runs = Vec::new();
    let mut block_breaks = Vec::new();
    let mut block_break_slots = Vec::new();
    let mut locked_spacing_ranges = Vec::new();
    let mut previous_source_block: Option<usize> = None;
    let mut images = Vec::new();
    let mut ruby = Vec::new();
    let mut generated_runs = Vec::new();
    let mut generated_decorations = Vec::new();
    let mut backgrounds = Vec::new();
    let mut artwork_blocks = 0;
    let mut inside_marker = false;
    let mut marked_element = None;
    let mut has_inline_block = false;
    let inline_candidates: Vec<_> = source.blocks[indices.clone()]
        .iter()
        .enumerate()
        .map(|(block_offset, block)| {
            let cell = table_cell(block, table_flow);
            let inline_text = if cell.is_none() {
                table_flow.and_then(|tables| {
                    inline_table_content(
                        source,
                        indices.start + block_offset,
                        block,
                        styles,
                        tables,
                        &roots_by_element,
                        generated_roots,
                    )
                })
            } else {
                None
            };
            (cell, inline_text)
        })
        .collect();
    let has_table = inline_candidates
        .iter()
        .any(|(cell, inline_text)| cell.is_some() || inline_text.is_some());
    let mut table: Option<Table> = None;
    let mut table_markers = Vec::new();
    let mut closed_table = false;
    let mut previous_space_after = false;
    for ((block_offset, block), (cell, inline_text)) in source.blocks[indices.clone()]
        .iter()
        .enumerate()
        .zip(inline_candidates)
    {
        let source_block_index = source_start + block_offset;
        let style = &styles[block.element];
        let table_root = table_owner(source, block, table_flow);
        let caption_owner = caption_owner_for_block(source, styles, block.element);
        let is_caption = caption_owner.is_some();
        let caption_element = caption_owner.unwrap_or(block.element);
        let previous_in_caption = is_caption
            && previous_source_block.is_some_and(|previous| {
                source
                    .blocks
                    .get(previous)
                    .is_some_and(|previous_block: &crate::source::Block| {
                        caption_owner_for_block(source, styles, previous_block.element)
                            == Some(caption_element)
                    })
            });
        let caption_root = is_caption
            .then(|| {
                std::iter::successors(Some(block.element), |&index| {
                    source.elements.get(index).and_then(|node| node.parent)
                })
                .find(|owner| roots_by_element.contains_key(owner))
            })
            .flatten();
        let caption_key = caption_root.and_then(|root| roots_by_element.get(&root).copied());
        let caption_cell = caption_key.and_then(|key| {
            let (columns, rtl) = table_flow
                .and_then(|tables| {
                    tables
                        .cells()
                        .iter()
                        .find(|(_, cell)| cell.table == key)
                        .map(|(_, cell)| (cell.columns, cell.rtl))
                })
                .or_else(|| {
                    source
                        .table_cells
                        .iter()
                        .find(|(_, cell)| cell.table == key)
                        .map(|(_, cell)| (cell.columns, cell.rtl))
                })?;
            let identity = caption_owner.unwrap_or(block.element);
            Cell::caption_identity(key, usize::MAX.checked_sub(identity)?, columns, rtl)
        });
        let cell_element =
            cell.and_then(|cell| table_cell_element(source, block, cell, table_flow));
        let table_path = cell.and_then(|cell| {
            let primary = primary_table.or_else(|| table.as_ref().map(|table| table.key))?;
            if cell.table == primary {
                Some(Vec::new())
            } else {
                table_path_to_primary(table_flow?, source, cell.table, primary)
            }
        });
        let caption_path = caption_key.and_then(|key| {
            let primary = primary_table
                .or_else(|| table.as_ref().map(|table| table.key))
                .unwrap_or(key);
            if key == primary {
                Some(Vec::new())
            } else {
                table_path_to_primary(table_flow?, source, key, primary)
            }
        });
        if caption_key.is_some() && (caption_cell.is_none() || caption_path.is_none()) {
            reject_none!();
        }
        if style.preformatted_spaces
            || style.page_breaks != Default::default()
            || style.writing_mode != writing_mode
            || cell.is_none()
                && (style.direction != styles[element].direction
                    || !allow_auto_rtl_paragraphs
                        && style.direction != parley::BaseDirection::Rtl
                        && crate::publisher_padding::paragraph_is_rtl(style.direction, &block.text))
            || table_root.is_some()
                && cell.is_none()
                && inline_text.is_none()
                && caption_key.is_none()
            || has_table
                && caption_key.is_none()
                && ((!block.images.is_empty() && cell.is_none() && inline_text.is_none())
                    || !block.ruby.is_empty() && cell.is_none() && inline_text.is_none())
        {
            reject_none!();
        }
        if style.flow.suppressed {
            continue;
        }
        let input = flow.layout_block(source, block)?;
        let has_inside_list_marker = block.list_item.is_some_and(|item| {
            item.first
                && styles[item.element].marker_position
                    == crate::list_marker::MarkerPosition::Inside
                && flow
                    .ordinal(item)
                    .and_then(|ordinal| styles[item.element].marker.label(ordinal))
                    .is_some()
        });
        let outside_list_marker = (table_flow.is_some() && cell.is_some())
            .then_some(block.list_item)
            .flatten()
            .filter(|item| {
                item.first
                    && styles[item.element].marker_position
                        == crate::list_marker::MarkerPosition::Outside
            })
            .and_then(|item| {
                flow.ordinal(item)
                    .and_then(|ordinal| styles[item.element].marker.label(ordinal))
                    .filter(|label| {
                        crate::list_marker::authored_prefix(input.text, label).is_none()
                    })
                    .map(|label| (item, label))
            });
        let has_generated_marker =
            marker.is_some() || has_inside_list_marker || outside_list_marker.is_some();
        if input
            .styled_text
            .iter()
            .any(|run| styles[run.element].display == crate::book_style::flow::Display::InlineTable)
            && inline_text.is_none()
        {
            reject_none!();
        }
        has_inline_block |= super::inline_blocks::contains_inline_block(&input, source, styles);
        // Keep the note container's marker once, at the start of the shaped
        // paragraph. It doesn't own a canonical span or add searchable text.
        if let Some(label) = marker.take()
            && crate::list_marker::authored_prefix(input.text, &label).is_none()
        {
            joined.text.push_str(&label);
            joined.text.push('\u{a0}');
            runs.push(StyledText {
                bytes: 0..joined.text.len(),
                element,
                language: block.language,
                hyphenation_language: source
                    .elements
                    .get(element)
                    .and_then(|owner| owner.resolved_hyphenation_language),
                preserve_whitespace: false,
            });
            inside_marker = true;
            marked_element = Some(element);
        }
        let view = flow
            .view(source, block)
            .map_err(|error| error.to_string())?;
        let (before_hosts, after_hosts) = if include_ancestor_generated {
            let generated_owner = if cell.is_some() {
                let Some(cell_element) = cell_element else {
                    reject_none!();
                };
                let cell_contains_join_owner = std::iter::successors(Some(element), |&index| {
                    source.elements.get(index).and_then(|node| node.parent)
                })
                .take(MAX_BLOCKS + 1)
                .any(|ancestor| ancestor == cell_element);
                if cell_contains_join_owner {
                    // A float nested in a table cell owns its own generated
                    // boundaries; an inline table joined into its parent uses
                    // the cell as the generated-content boundary.
                    element
                } else {
                    cell_element
                }
            } else {
                element
            };
            let Some(hosts) = ancestor_generated_hosts(
                source,
                styles,
                indices.clone(),
                source_block_index,
                generated_owner,
            ) else {
                reject_none!();
            };
            hosts
        } else {
            (vec![block.element], vec![block.element])
        };
        let Ok(decorated) =
            generated::Plan::compose_with_edges(&input, &view, styles, &before_hosts, &after_hosts)
        else {
            reject_none!();
        };
        let text = decorated
            .as_ref()
            .map_or(input.text, |part| part.text.text.as_str());
        if input.text.is_empty()
            && input.images.is_empty()
            && !has_generated_marker
            && text.is_empty()
        {
            continue;
        }
        if joined.text.len() + 1 + text.len().max(1) > MAX_BYTES {
            reject_none!();
        }
        let leading_space = block
            .flow_origins
            .starts_with_collapsible_space(|element| styles[element].flow.suppressed);
        let joined_cell = cell.and_then(|cell| {
            table_path
                .as_ref()
                .and_then(|path| path.first().map(|(_, host, _)| *host))
                .or(Some(cell))
        });
        let same_cell = joined_cell.is_some_and(|cell| {
            table.as_ref().is_some_and(|table| {
                table
                    .cells
                    .last()
                    .is_some_and(|(_, _, previous)| *previous == cell)
            })
        });
        let mut caption_separator = None;
        if is_caption && caption_key.is_some() && (!joined.text.is_empty() || previous_in_caption) {
            let separator = joined.text.len();
            joined.text.push('\n');
            caption_separator = Some(separator);
            block_breaks.push(separator);
            if let Some(previous) = previous_source_block {
                block_break_slots.push((previous, source_block_index));
            }
            runs.push(StyledText {
                bytes: separator..separator + 1,
                element,
                language: block.language,
                hyphenation_language: source
                    .elements
                    .get(element)
                    .and_then(|owner| owner.resolved_hyphenation_language),
                preserve_whitespace: true,
            });
        } else if hard_breaks_between_blocks
            && let Some(previous) = previous_source_block
            && (!joined.text.is_empty() || !images.is_empty())
        {
            let separator = joined.text.len();
            joined.text.push('\n');
            block_breaks.push(separator);
            block_break_slots.push((previous, source_block_index));
            runs.push(StyledText {
                bytes: separator..separator + 1,
                element,
                language: block.language,
                hyphenation_language: source
                    .elements
                    .get(element)
                    .and_then(|owner| owner.resolved_hyphenation_language),
                preserve_whitespace: true,
            });
        } else if same_cell && !joined.text.is_empty() {
            let separator = joined.text.len();
            joined.text.push('\n');
            let (Some(cell), Some(previous), Some(table)) =
                (joined_cell, previous_source_block, table.as_mut())
            else {
                reject_none!();
            };
            let suppressed_between = previous
                .checked_add(1)
                .and_then(|first| source.blocks.get(first..source_block_index))
                .is_some_and(|blocks| {
                    blocks
                        .iter()
                        .all(|block| styles[block.element].flow.suppressed)
                });
            let nested_table_between = table_flow.is_some_and(|tables| {
                previous
                    .checked_add(1)
                    .and_then(|first| source.blocks.get(first..source_block_index))
                    .is_some_and(|blocks| {
                        blocks.iter().all(|block| {
                            styles[block.element].flow.suppressed
                                || table_cell(block, Some(tables)).is_some_and(|between| {
                                    table_is_nested_in(tables, source, between.table, table.key)
                                })
                        })
                    })
            });
            if !suppressed_between && !nested_table_between {
                // Visible empty or differently owned blocks between the
                // paragraphs need the full block-flow margin collapse. A
                // nested table is atomic in this host cell, so its own source
                // blocks may sit between the two host paragraphs.
                reject_none!();
            }
            table.flow_breaks.push(TableFlowBreak {
                cell,
                offset: separator,
                previous_block: previous,
                next_block: source_block_index,
            });
        } else if (space_between_blocks || previous_space_after || leading_space)
            && !joined.text.is_empty()
            && !joined.text.ends_with(char::is_whitespace)
            && !text.starts_with(char::is_whitespace)
        {
            let space = joined.text.len();
            joined.text.push(' ');
            if lock_inter_block_space {
                locked_spacing_ranges.push(space..space + 1);
            }
        }
        let cell_start = joined.text.len();
        // A joined table cell may contain several list items. Keep each
        // supported inside marker in generated layout text, while leaving it
        // out of canonical source pieces, search text, and saved anchors.
        // Outside markers remain separate table metadata so the cell renderer
        // can give each nested list level its own gutter.
        if let Some(item) = block.list_item.filter(|item| item.first)
            && marked_element != Some(item.element)
            && styles[item.element].marker_position == crate::list_marker::MarkerPosition::Inside
            && let Some(label) = flow
                .ordinal(item)
                .and_then(|ordinal| styles[item.element].marker.label(ordinal))
            && crate::list_marker::authored_prefix(text, &label).is_none()
        {
            let marker_start = joined.text.len();
            joined.text.push_str(&label);
            joined.text.push('\u{a0}');
            runs.push(StyledText {
                bytes: marker_start..joined.text.len(),
                element: item.element,
                language: block.language,
                hyphenation_language: source
                    .elements
                    .get(item.element)
                    .and_then(|owner| owner.resolved_hyphenation_language),
                preserve_whitespace: false,
            });
            inside_marker = true;
            marked_element = Some(item.element);
        }
        if joined.text.len() + text.len() > MAX_BYTES {
            reject_none!();
        }
        let offset = joined.text.len();
        if let (Some((item, label)), Some(cell)) = (outside_list_marker, cell) {
            table_markers.push(TableMarker {
                offset,
                element: item.element,
                depth: item.depth,
                label,
                cell,
            });
        }
        let source_text_nodes = joined_text_node_ranges(block, &view, decorated.as_ref(), offset);
        joined.text.push_str(text);
        if let Some(mapped) = source_text_nodes {
            if let Some(ranges) = &mut joined.source_text_node_ranges {
                ranges.extend(mapped);
            }
        } else {
            joined.source_text_node_ranges = None;
        }
        let table_text_background = if has_table && cell.is_some() && !text.is_empty() {
            cell_element.and_then(|cell_element| {
                std::iter::successors(Some(block.element), |&owner| {
                    source
                        .elements
                        .get(owner)
                        .and_then(|element| element.parent)
                })
                .take_while(|&owner| owner != cell_element)
                .filter(|&owner| {
                    matches!(
                        styles[owner].display,
                        crate::book_style::flow::Display::Block
                            | crate::book_style::flow::Display::RunIn
                            | crate::book_style::flow::Display::LegacyListItem
                            | crate::book_style::flow::Display::ListItem
                    )
                })
                .find_map(|owner| {
                    styles[owner]
                        .background
                        .filter(|_| styles[owner].flow.painted)
                })
            })
        } else {
            None
        };
        if let Some(gray) = table_text_background {
            // Keep a text-bearing cell child's own background attached to its
            // source range when sibling paragraphs are joined into one cell
            // layout. Box geometry remains on the ordinary table path.
            backgrounds.push(TextBackground {
                bytes: offset..joined.text.len(),
                gray,
            });
        }
        if include_wrapper_backgrounds {
            let mut ancestor = source.elements[block.element].parent;
            while let Some(owner) = ancestor {
                if owner == element {
                    break;
                }
                if let Some(gray) = styles[owner]
                    .background
                    .filter(|_| styles[owner].flow.painted)
                {
                    backgrounds.push(TextBackground {
                        bytes: offset..joined.text.len(),
                        gray,
                    });
                }
                ancestor = source.elements[owner].parent;
            }
            if block.element != element
                && let Some(gray) = style.background.filter(|_| style.flow.painted)
            {
                backgrounds.push(TextBackground {
                    bytes: offset..joined.text.len(),
                    gray,
                });
            }
        }
        // A nested table caption can inherit its enclosing table cell from
        // source-flow lookup. Keep it on the caption path so the compact table
        // painter can place its synthetic full-width row at caption-side.
        if let Some(cell) = cell.filter(|_| caption_key.is_none()) {
            if closed_table
                || !note_tables.contains_key(&cell.table)
                || primary_table.is_some() && table_path.is_none()
                || input.text.is_empty() && input.images.is_empty() && !has_generated_marker
                || matches!(cell.table, TableKey::Native(_)) && cell_element.is_none()
            {
                reject_none!();
            }
            if table.is_none() {
                let key = primary_table.unwrap_or(cell.table);
                let Some(root) = note_tables.get(&key).copied().or(table_root) else {
                    reject_none!();
                };
                table = Some(Table {
                    key,
                    element: root,
                    row_sources: row_sources_for(key),
                    inline_tracks,
                    cells: Vec::new(),
                    inline_blocks: Vec::new(),
                    markers: Vec::new(),
                    flow_breaks: Vec::new(),
                    children: Vec::new(),
                    captions: Vec::new(),
                });
            }
            let group = table.as_mut().unwrap();
            if group.key != cell.table && (primary_table != Some(group.key) || table_path.is_none())
            {
                reject_none!();
            }
            let range = cell_start..joined.text.len();
            let mut target = group;
            if let Some(path) = table_path.as_deref() {
                for &(host_element, host_cell, nested_key) in path {
                    append_table_cell(target, host_element, range.clone(), host_cell)
                        .ok_or_else(|| {
                            format!(
                                "Inline nested table host cells are not source ordered: table {:?}, new ({host_element}, {:?}, {:?}), prior {:?}",
                                target.key, range, host_cell, target.cells
                            )
                        })?;
                    let Some(&nested_root) = note_tables.get(&nested_key) else {
                        reject_none!();
                    };
                    target = ensure_nested_table(
                        target,
                        nested_key,
                        nested_root,
                        host_cell,
                        row_sources_for(nested_key),
                        range.clone(),
                    );
                }
            }
            append_table_cell(target, cell_element.unwrap_or(block.element), range.clone(), cell)
                .ok_or_else(|| {
                    format!(
                        "Inline nested table cells are not source ordered: table {:?}, new ({}, {:?}, {:?}), prior {:?}",
                        target.key,
                        cell_element.unwrap_or(block.element),
                        range,
                        cell,
                        target.cells
                    )
                })?;
        } else if let Some(inline_text) = inline_text.as_ref() {
            if closed_table || !note_tables.contains_key(&inline_text.key) {
                reject_none!();
            }
            if table.is_none() {
                table = Some(Table {
                    key: inline_text.key,
                    element: inline_text.element,
                    row_sources: row_sources_for(inline_text.key),
                    inline_tracks,
                    cells: Vec::new(),
                    inline_blocks: Vec::new(),
                    markers: Vec::new(),
                    flow_breaks: Vec::new(),
                    children: Vec::new(),
                    captions: Vec::new(),
                });
            }
            let group = table.as_mut().unwrap();
            if group.key != inline_text.key || group.element != inline_text.element {
                reject_none!();
            }
            let Some(table_flow) = table_flow else {
                reject_none!();
            };
            let generated_owners = decorated.as_ref().map(|part| {
                generated_text_cell_owners(
                    source,
                    source_block_index,
                    block,
                    table_flow,
                    &roots_by_element,
                    inline_text.element,
                    inline_text.key,
                    part,
                )
            });
            let mut mapped_cells = Vec::with_capacity(inline_text.cells.len());
            for (cell_element, source_range, cell) in &inline_text.cells {
                let Some(range) = inline_table_cell_layout_range(
                    source,
                    &view,
                    decorated.as_ref(),
                    generated_owners.as_ref(),
                    (*source_range).clone(),
                    *cell,
                    input.text,
                ) else {
                    reject_none!();
                };
                mapped_cells.push((*cell_element, range.clone(), *cell));
                let range = offset + range.start..offset + range.end;
                if group
                    .cells
                    .last()
                    .is_some_and(|(_, _, previous_cell)| *previous_cell == *cell)
                {
                    let (previous_element, previous_range, _) = group.cells.last_mut().unwrap();
                    let whitespace = joined.text.get(previous_range.end..range.start);
                    if *previous_element != *cell_element
                        || previous_range.end > range.start
                        || whitespace.is_none_or(|text| !text.chars().all(char::is_whitespace))
                    {
                        reject_none!();
                    }
                    previous_range.end = range.end;
                } else {
                    if group
                        .cells
                        .iter()
                        .any(|(_, _, previous)| *previous == *cell)
                        || group.cells.len() >= 64
                    {
                        reject_none!();
                    }
                    group.cells.push((*cell_element, range, *cell));
                }
            }
            for (member, row, source_range, cell) in &inline_text.inline_blocks {
                if !mapped_cells
                    .iter()
                    .any(|(_, _, candidate)| candidate == cell)
                {
                    reject_none!();
                }
                let Some(range) = inline_table_cell_layout_range(
                    source,
                    &view,
                    decorated.as_ref(),
                    generated_owners.as_ref(),
                    source_range.clone(),
                    *cell,
                    input.text,
                ) else {
                    reject_none!();
                };
                let range = offset + range.start..offset + range.end;
                if group.inline_blocks.last().is_some_and(|previous| {
                    previous.element == *member
                        && previous.row == *row
                        && previous.cell == *cell
                        && previous.range.end == range.start
                }) {
                    group.inline_blocks.last_mut().unwrap().range.end = range.end;
                } else {
                    group.inline_blocks.push(InlineTableInlineBlock {
                        element: *member,
                        row: *row,
                        range,
                        cell: *cell,
                    });
                }
            }
            if let Some(part) = decorated.as_ref() {
                for run in &part.typography {
                    if let Some(host) = run
                        .host
                        .filter(|&host| generated_host_is_within(source, host, inline_text.element))
                    {
                        let Some(Some(owner)) = generated_owners
                            .as_ref()
                            .and_then(|owners| owners.get(&host))
                        else {
                            reject_none!();
                        };
                        if !mapped_cells.iter().any(|(_, range, cell)| {
                            cell == owner
                                && range.start <= run.bytes.start
                                && run.bytes.end <= range.end
                        }) {
                            reject_none!();
                        }
                    }
                }
            }
        } else if let (Some(caption_key), Some(caption_root), Some(caption_path)) =
            (caption_key, caption_root, caption_path.as_deref())
        {
            if closed_table {
                reject_none!();
            }
            let group_key = primary_table.unwrap_or(caption_key);
            if table.is_none() {
                let Some(root) = note_tables.get(&group_key).copied() else {
                    reject_none!();
                };
                table = Some(Table {
                    key: group_key,
                    element: root,
                    row_sources: row_sources_for(group_key),
                    inline_tracks,
                    cells: Vec::new(),
                    inline_blocks: Vec::new(),
                    markers: Vec::new(),
                    flow_breaks: Vec::new(),
                    children: Vec::new(),
                    captions: Vec::new(),
                });
            }
            let group = table.as_mut().unwrap();
            if group.key != group_key || !note_tables.contains_key(&caption_key) {
                reject_none!();
            }
            let range = cell_start..joined.text.len();
            let mut target = group;
            for &(host_element, host_cell, nested_key) in caption_path {
                append_table_cell(target, host_element, range.clone(), host_cell)
                    .ok_or("Inline nested table caption is not source ordered")?;
                let Some(&nested_root) = note_tables.get(&nested_key) else {
                    reject_none!();
                };
                target = ensure_nested_table(
                    target,
                    nested_key,
                    nested_root,
                    host_cell,
                    row_sources_for(nested_key),
                    range.clone(),
                );
            }
            if target.key != caption_key || target.element != caption_root {
                reject_none!();
            }
            let bottom = styles[caption_element].caption_bottom;
            let merge_caption = previous_in_caption
                && target.captions.iter().any(|caption| {
                    caption.element == caption_element
                        && caption.bottom == bottom
                        && caption.cell == caption_cell
                });
            if merge_caption {
                let previous = previous_source_block.ok_or("Missing previous caption block")?;
                let suppressed_between = previous
                    .checked_add(1)
                    .and_then(|first| source.blocks.get(first..source_block_index))
                    .is_some_and(|blocks| {
                        blocks
                            .iter()
                            .all(|block| styles[block.element].flow.suppressed)
                    });
                if !suppressed_between {
                    reject_none!();
                }
                target.flow_breaks.push(TableFlowBreak {
                    cell: caption_cell.ok_or("Missing caption cell identity")?,
                    offset: caption_separator.ok_or("Missing caption paragraph separator")?,
                    previous_block: previous,
                    next_block: source_block_index,
                });
            }
            if let Some(caption) = target.captions.iter_mut().find(|caption| {
                caption.element == caption_element
                    && caption.bottom == bottom
                    && caption.cell == caption_cell
                    && merge_caption
            }) {
                if range.start < caption.range.end {
                    reject_none!();
                }
                caption.range.end = range.end;
            } else {
                target.captions.push(TableCaption {
                    element: caption_element,
                    range,
                    bottom,
                    cell: caption_cell,
                    source_cell: None,
                });
            }
        } else if table.is_some() {
            closed_table = true;
        }
        if let Some(inline_text) = inline_text.as_ref() {
            let Some(table_flow) = table_flow else {
                reject_none!();
            };
            let Some(group) = table.as_ref() else {
                reject_none!();
            };
            for image in input.images.iter() {
                let Some((root, _, cell)) =
                    inline_table_element_cell(source, image.element, table_flow, &roots_by_element)
                else {
                    reject_none!();
                };
                let image_offset = offset + image.offset;
                if root != inline_text.element
                    || cell.table != inline_text.key
                    || !group.cells.iter().any(|(_, range, candidate)| {
                        *candidate == cell
                            && range.start <= image_offset
                            && image_offset <= range.end
                    })
                {
                    reject_none!();
                }
            }
            for annotation in input.ruby.iter() {
                let Some((root, _, cell)) = inline_table_element_cell(
                    source,
                    annotation.element,
                    table_flow,
                    &roots_by_element,
                ) else {
                    reject_none!();
                };
                let start = offset + annotation.bytes.start;
                let end = offset + annotation.bytes.end;
                if root != inline_text.element
                    || cell.table != inline_text.key
                    || !group.cells.iter().any(|(_, range, candidate)| {
                        *candidate == cell && range.start <= start && end <= range.end
                    })
                {
                    reject_none!();
                }
            }
        }
        let styled: &[StyledText] = decorated
            .as_ref()
            .map_or(&input.styled_text, |part| part.runs.as_slice());
        runs.extend(styled.iter().map(|run| StyledText {
            bytes: offset + run.bytes.start..offset + run.bytes.end,
            element: run.element,
            language: run.language,
            hyphenation_language: run.hyphenation_language,
            preserve_whitespace: run.preserve_whitespace,
        }));
        images.extend(input.images.iter().map(|mut image| {
            if let Some(part) = &decorated {
                image.offset = part.artwork_offset(source, image.element, image.offset);
            }
            image.offset += offset;
            let image_cell = if is_caption {
                caption_cell
            } else {
                cell.or_else(|| {
                    let inline_text = inline_text.as_ref()?;
                    let table_flow = table_flow?;
                    let (root, _, cell) = inline_table_element_cell(
                        source,
                        image.element,
                        table_flow,
                        &roots_by_element,
                    )?;
                    (root == inline_text.element && cell.table == inline_text.key).then_some(cell)
                })
            };
            let background = include_wrapper_backgrounds
                .then(|| image_box_background(source, styles, image.element, element))
                .flatten();
            (block.key, image, background, image_cell)
        }));
        for mut annotation in input.ruby.iter() {
            if let Some(part) = &decorated {
                let mut spans = part.text.layout_spans(&annotation.bytes);
                let Some(first) = spans.next() else {
                    reject_none!();
                };
                let end = spans.last().map_or(first.end, |span| span.end);
                annotation.bytes = first.start..end;
            }
            annotation.bytes = offset + annotation.bytes.start..offset + annotation.bytes.end;
            if include_wrapper_backgrounds {
                annotation.background =
                    ruby_box_background(source, styles, annotation.element, element);
            }
            ruby.push(annotation);
        }
        let projection = flow.shared(block.key);
        if let Some(part) = decorated {
            joined
                .pieces
                .extend(part.source_parts().map(|(visible, drawing)| Piece {
                    block: block.key,
                    joined: offset + drawing.start..offset + drawing.end,
                    visible_start: visible.start,
                    projected: projection.clone(),
                }));
            for decoration in &part.decoration_ranges {
                let mut decoration = decoration.clone();
                decoration.range = offset + decoration.range.start..offset + decoration.range.end;
                decoration.source_at = offset
                    + part
                        .layout_offset(
                            decoration.source_at,
                            crate::flow_projection::Affinity::After,
                        )
                        .unwrap_or(decoration.range.start - offset);
                if let Some(block_text) = &mut decoration.block_text {
                    *block_text = offset + block_text.start..offset + block_text.end;
                }
                generated_decorations.push(decoration);
            }
            generated_runs.extend(part.typography.into_iter().map(|mut run| {
                run.bytes = offset + run.bytes.start..offset + run.bytes.end;
                joined.decorations.push(run.bytes.clone());
                run
            }));
        } else if !input.text.is_empty() {
            joined.pieces.push(Piece {
                block: block.key,
                joined: offset..joined.text.len(),
                visible_start: 0,
                projected: projection,
            });
        }
        if input.text.is_empty() {
            // Keep the inline box between its neighboring source blocks.
            // The separating space has no canonical text offset. An empty
            // block that draws nothing (such as a hidden backlink after a list
            // marker's no-break space) adds no second space after whitespace.
            if (space_between_blocks
                || block
                    .inline_whitespace_after
                    .iter()
                    .any(|&element| !styles[element].flow.suppressed))
                && !(input.images.is_empty() && joined.text.ends_with(char::is_whitespace))
            {
                let space = joined.text.len();
                joined.text.push(' ');
                if lock_inter_block_space {
                    locked_spacing_ranges.push(space..space + 1);
                }
            }
            artwork_blocks += 1;
        }
        previous_space_after = block
            .flow_origins
            .ends_with_collapsible_space(|element| styles[element].flow.suppressed)
            || block
                .inline_whitespace_after
                .iter()
                .any(|&element| !styles[element].flow.suppressed);
        previous_source_block = Some(source_block_index);
    }
    if let Some(table) = &mut table {
        table.markers.extend(table_markers);
        if let Some(table_flow) = table_flow {
            let key = table.key;
            let Some(empty_markers) = empty_inline_table_markers(
                source,
                styles,
                flow,
                table_flow,
                &roots_by_element,
                table,
                joined.text.len(),
            ) else {
                reject_none!();
            };
            table.markers.extend(empty_markers);
            let structural_cells: Vec<_> = table_flow
                .cells()
                .iter()
                .copied()
                .filter(|(_, cell)| cell.table == key)
                .collect();
            for (cell_element, cell) in structural_cells {
                if styles[cell_element].flow.suppressed
                    || table.cells.iter().any(|(_, _, existing)| *existing == cell)
                {
                    continue;
                }
                if styles[cell_element].generated.is_some() || table.cells.len() >= 64 {
                    reject_none!();
                }
                let offset = joined.text.len();
                table.cells.push((cell_element, offset..offset, cell));
                artwork_blocks += 1;
            }
            if matches!(table.key, TableKey::Css(_)) {
                let explicit_cells = table
                    .cells
                    .iter()
                    .filter(|(_, _, cell)| !cell.anonymous)
                    .map(|(element, range, cell)| (*element, range.clone(), *cell))
                    .collect::<Vec<_>>();
                for (cell_element, range, cell) in explicit_cells {
                    let Some(members) = explicit_cell_inline_block_members(
                        source,
                        styles,
                        &runs,
                        &range,
                        cell_element,
                    ) else {
                        continue;
                    };
                    for (member, row, range) in members {
                        if let Some(existing) = table.inline_blocks.iter_mut().find(|previous| {
                            previous.element == member
                                && previous.row == row
                                && previous.cell == cell
                                && previous.range.start <= range.end
                                && range.start <= previous.range.end
                        }) {
                            existing.range.start = existing.range.start.min(range.start);
                            existing.range.end = existing.range.end.max(range.end);
                        } else {
                            table.inline_blocks.push(InlineTableInlineBlock {
                                element: member,
                                row,
                                range,
                                cell,
                            });
                        }
                    }
                }
                table
                    .inline_blocks
                    .sort_unstable_by_key(|member| member.range.start);
            }
            table
                .cells
                .sort_unstable_by_key(|(_, _, cell)| (cell.row, cell.column));
        }
        if table_cell_count(source, table.key, table_flow) != table.cells.len() {
            reject_none!();
        }
    }
    if has_inline_block {
        if !generated_decorations.is_empty() && table.is_none() {
            reject_none!();
        }
        if writing_mode != crate::book_style::WritingMode::Horizontal {
            reject_none!();
        }
        if let Some(table) = table.as_ref() {
            if !inline_blocks_belong_to_css_table_cells(
                element,
                &runs,
                &joined.text,
                source,
                styles,
                table,
            ) {
                reject_none!();
            }
        } else {
            if !images.is_empty() || !ruby.is_empty() || !generated_runs.is_empty() {
                reject_none!();
            }
            let host = flow.layout_block(source, &source.blocks[indices.start])?;
            let candidate = host.text_fragment(element, &joined.text, runs.clone());
            if !super::inline_blocks::has_supported_inline_block(&candidate, source, styles) {
                reject_none!();
            }
        }
    }
    let visible_table = table.as_ref().is_some_and(|table| {
        !table.markers.is_empty() || !joined.text.trim().is_empty() || !images.is_empty()
    });
    Ok(((!joined.pieces.is_empty() || visible_table)
        && (inside_marker || visible_table || joined.pieces.len() + artwork_blocks > 1))
        .then_some(Fragment {
            element,
            end_index,
            runs,
            block_breaks,
            block_break_slots,
            images,
            ruby,
            generated: generated_runs,
            generated_decorations,
            backgrounds,
            table,
            layout: Arc::new(joined),
            locked_spacing_ranges,
        }))
}

impl Piece {
    pub(crate) fn joined_span(&self, visible: Range<usize>) -> Option<Range<usize>> {
        let start = visible.start.max(self.visible_start);
        let end = visible.end.min(self.visible_start + self.joined.len());
        let bias = self.joined.start;
        (start < end).then(|| bias + start - self.visible_start..bias + end - self.visible_start)
    }
}

/// Assign block-wrapper pseudo text to the first or last visible source block
/// under that wrapper. The owner is included so a bounded float owner or table
/// cell can retain its own `::before` and `::after` text around its contents.
fn ancestor_generated_hosts(
    source: &Source,
    styles: &[Style],
    indices: Range<usize>,
    block_index: usize,
    owner: usize,
) -> Option<(Vec<usize>, Vec<usize>)> {
    if !indices.contains(&block_index) {
        return None;
    }
    let block_element = source.blocks.get(block_index)?.element;
    let mut chain = Vec::new();
    let mut current = block_element;
    loop {
        chain.push(current);
        if current == owner {
            break;
        }
        if chain.len() > MAX_BLOCKS {
            return None;
        }
        current = source.elements.get(current)?.parent?;
    }
    chain.reverse();

    let contains_visible_block = |ancestor: usize, candidate: usize| {
        let block = &source.blocks[candidate];
        !styles[block.element].flow.suppressed
            && (!block.text.is_empty()
                || !block.ruby.is_empty()
                || block
                    .images
                    .iter()
                    .any(|image| !styles[image.element].flow.suppressed))
            && std::iter::successors(Some(block.element), |&element| {
                source.elements.get(element).and_then(|node| node.parent)
            })
            .take(MAX_BLOCKS + 1)
            .any(|element| element == ancestor)
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    for host in chain {
        let is_block = host == block_element;
        let host_style = styles.get(host)?;
        let generated = host_style.generated.as_ref();
        let pseudo_visible = host_style.flow.painted;
        let has_before = generated.is_some_and(|parts| parts[0].is_some());
        let has_after = generated.is_some_and(|parts| parts[1].is_some());
        let is_first_descendant =
            !(indices.start..block_index).any(|candidate| contains_visible_block(host, candidate));
        let is_last_descendant = !(block_index + 1..indices.end)
            .any(|candidate| contains_visible_block(host, candidate));
        if is_block || (pseudo_visible && has_before && is_first_descendant) {
            before.push(host);
        }
        if is_block || (pseudo_visible && has_after && is_last_descendant) {
            after.push(host);
        }
    }
    Some((before, after))
}

/// Map canonical text-node ranges through the block's flow projection and any
/// generated-text composition into the joined paragraph's visible offsets.
fn joined_text_node_ranges(
    block: &crate::source::Block,
    view: &Projection<'_>,
    decorated: Option<&generated::Plan<'_>>,
    joined_offset: usize,
) -> Option<Vec<Range<usize>>> {
    let source_parts: Vec<_> =
        decorated.map_or_else(Vec::new, |part| part.source_parts().collect());
    let mut mapped = Vec::new();
    for source_node in &block.text_node_ranges {
        if source_node.is_empty() {
            continue;
        }
        for visible in view.layout_spans(source_node.clone())? {
            if decorated.is_none() {
                mapped.push(joined_offset + visible.start..joined_offset + visible.end);
                continue;
            }
            let first = source_parts.partition_point(|(source, _)| source.end <= visible.start);
            let mut covered_until = visible.start;
            for (source, drawing) in &source_parts[first..] {
                if source.start >= visible.end {
                    break;
                }
                let start = visible.start.max(source.start);
                let end = visible.end.min(source.end);
                if start < end {
                    if start != covered_until {
                        return None;
                    }
                    mapped.push(
                        joined_offset + drawing.start + start - source.start
                            ..joined_offset + drawing.start + end - source.start,
                    );
                    covered_until = end;
                }
            }
            if covered_until != visible.end {
                return None;
            }
        }
    }
    Some(mapped)
}

impl JoinedNote {
    pub(crate) fn source_location(
        &self,
        offset: usize,
        affinity: Affinity,
    ) -> Option<(usize, usize)> {
        let index = self
            .decorations
            .partition_point(|range| range.end <= offset);
        if self.decorations.get(index).is_some_and(|range| {
            range.contains(&offset) && (offset > range.start || affinity == Affinity::After)
        }) {
            return None;
        }
        let piece = match affinity {
            Affinity::Before => self
                .pieces
                .iter()
                .find(|piece| piece.joined.start < offset && offset <= piece.joined.end)
                .or_else(|| {
                    self.pieces
                        .iter()
                        .find(|piece| piece.joined.start == offset)
                }),
            Affinity::After => self
                .pieces
                .iter()
                .find(|piece| piece.joined.contains(&offset))
                .or_else(|| self.pieces.iter().find(|piece| piece.joined.end == offset)),
        }?;
        let offset = piece.visible_start + offset - piece.joined.start;
        let source = match &piece.projected {
            Some(view) => view.source_offset(offset, affinity)?,
            None => offset,
        };
        Some((piece.block, source))
    }

    pub(super) fn project_line(&self, line: &mut Line, bytes: Range<usize>) {
        self.project_ranges(line, &[bytes]);
    }

    pub(crate) fn project_ranges(&self, line: &mut Line, ranges: &[Range<usize>]) {
        let mut spans = Vec::new();
        for piece in &self.pieces {
            for bytes in ranges {
                let start = bytes.start.max(piece.joined.start);
                let end = bytes.end.min(piece.joined.end);
                if start >= end {
                    continue;
                }
                let origin = piece.joined.start;
                let local =
                    piece.visible_start + start - origin..piece.visible_start + end - origin;
                if let Some(projected) = &piece.projected {
                    spans.extend(projected.runs().iter().filter_map(|run| {
                        let start = local.start.max(run.layout.start);
                        let end = local.end.min(run.layout.end);
                        (start < end && !run.source.is_empty()).then(|| {
                            let bias = run.source.start;
                            (
                                piece.block,
                                bias + (start - run.layout.start)..bias + (end - run.layout.start),
                            )
                        })
                    }));
                } else {
                    spans.push((piece.block, local));
                }
            }
        }
        line.set_joined_sources(spans);
    }

    pub(crate) fn joined_spans(&self, block: usize, source: Range<usize>) -> Vec<Range<usize>> {
        let mut spans = Vec::new();
        for piece in self.pieces.iter().filter(|piece| piece.block == block) {
            let visible = match &piece.projected {
                Some(projection) => projection.layout_spans(source.clone()),
                None => Some(
                    (!source.is_empty())
                        .then_some(source.clone())
                        .into_iter()
                        .collect(),
                ),
            };
            let Some(visible) = visible else {
                continue;
            };
            for range in visible {
                let start = range.start.max(piece.visible_start);
                let end = range.end.min(piece.visible_start + piece.joined.len());
                if start < end {
                    let bias = piece.joined.start;
                    spans
                        .push(bias + start - piece.visible_start..bias + end - piece.visible_start);
                }
            }
        }
        spans
    }
}
