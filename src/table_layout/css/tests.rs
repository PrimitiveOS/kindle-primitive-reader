use crate::{BlockWidthMode, Book, Engine, Probe, Settings, selection::HighlightRect};

#[test]
fn native_column_span_does_not_depend_on_selector_attribute_cache() {
    let extra = (0..40)
        .map(|index| format!("data-extra-{index}='x'"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = crate::source::Source::parse(&format!(
        "<html><body><table><colgroup id='columns' {extra} span='3'></colgroup>\
         <tr><td>A</td><td>B</td><td>C</td></tr></table></body></html>"
    ))
    .unwrap();
    let columns = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("columns"))
        .unwrap();
    assert_eq!(super::column_span(&source, columns), Some(3));
}

#[test]
fn block_css_table_cells_keep_inside_and_outside_list_markers() {
    use crate::book_style::BookStyle;

    let markup = |position: &str| {
        format!(
            r#"<html><head><style>
                .grid {{ display:table }} .row {{ display:table-row }}
                .cell {{ display:table-cell }}
                li {{ list-style-position:{position} }}
            </style></head><body>
              <div class="grid" id="grid"><div class="row">
                <div class="cell"><ul><li>One list entry</li></ul></div>
                <div class="cell">Second cell</div>
              </div></div>
            </body></html>"#
        )
    };
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    for position in ["inside", "outside"] {
        let source = crate::source::Source::parse(&markup(position)).unwrap();
        let styles =
            BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
        let grid = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some("grid"))
            .unwrap();
        let plan = super::CssTables::plan(&source, &styles)
            .expect("block CSS table keeps a supported list marker");
        assert!(plan.grid(grid).is_some());
        let table_flow =
            crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
        let list_block = source
            .blocks
            .iter()
            .find(|block| block.list_item.is_some())
            .expect("list item has a canonical block");
        assert!(table_flow.block_cell(list_block).is_some());
    }
}

#[test]
fn block_display_table_cell_with_vertical_align_becomes_anonymous_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table } .row { display:table-row }
    </style></head><body>
      <div class="grid" id="grid"><div class="row">
        <td id="demoted" style="display:block;vertical-align:bottom">Cell content</td>
        <td id="neighbor" style="display:block">Neighbor</td>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let demoted = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("demoted"))
        .unwrap();
    let neighbor = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("neighbor"))
        .unwrap();
    assert_eq!(
        styles[demoted].display,
        crate::book_style::flow::Display::Block
    );
    assert!(styles[demoted].table_valign_explicit);

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let cell = flow.cell(demoted).expect("demoted cell reaches CSS fix-up");
    assert!(cell.anonymous);
    assert_eq!(flow.cell(neighbor), Some(cell));
}

#[test]
fn inline_block_in_css_inline_table_row_joins_its_anonymous_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; box-sizing:border-box; width:180px; min-width:220px; max-width:200px; background:#ddd; padding:10px; border:2px solid #000 }
    </style></head><body>
      <p>Before <span class="grid" id="grid"><span class="row" id="row">
        <span class="badge" id="badge">Inline badge</span>
        <span class="cell" id="cell">Neighbor</span>
      </span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let badge = element("badge");
    let cell = element("cell");
    assert_eq!(
        styles[badge].display,
        crate::book_style::flow::Display::InlineBlock
    );
    assert!(super::anonymous_cell_style(&styles[badge]));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let anonymous = flow
        .cell(badge)
        .expect("inline-block child reaches anonymous table-cell fix-up");
    let explicit = flow.cell(cell).expect("explicit cell remains in the grid");
    assert!(anonymous.anonymous);
    assert!(
        !anonymous.styled_anonymous,
        "the child's decoration stays local when direct row prose shares its generated cell"
    );
    assert_eq!(anonymous.table, crate::table_layout::TableKey::Css(grid));
    assert_eq!(explicit.column, anonymous.column + 1);
}

#[test]
fn css_inline_table_paints_an_isolated_auto_sized_inline_block_cell() {
    let html = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; background:#ddd; padding:2px 4px; border:1px solid #000 }
    </style></head><body><p>
      <span class="grid"><span class="row">
        <span class="badge" id="badge">Badge</span>
        <span class="cell" id="neighbor">Neighbor</span>
      </span></span>
    </p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, badge) = rect(&reader, "badge", "Badge");
    let (_, neighbor) = rect(&reader, "neighbor", "Neighbor");
    assert!(badge.x + badge.width < neighbor.x);
    assert!(
        reader.capture(0).unwrap().contains(&221),
        "the inline-block background is painted by the anonymous-cell box"
    );
}

#[test]
fn css_inline_table_keeps_inline_block_siblings_atomic_in_one_anonymous_cell() {
    use crate::book_style::BookStyle;
    use base64::Engine as _;

    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../../icon.png"));
    let html = format!(
        r#"<html><head><style>
        .grid {{ display:inline-table }} .row {{ display:table-row }}
        .cell {{ display:table-cell }}
        img {{ width:24px; height:24px }}
        .inner img {{ width:12px; height:12px }}
        .first {{ display:inline-block; width:108px; background:#ddd; padding:3px 5px; border:1px solid #000 }}
        .inner {{ display:inline-block; background:#bbb; padding:1px 3px; border:1px solid #000 }}
        .second {{ display:inline-block; width:124px; background:#aaa; padding:3px 5px; border:2px solid #000 }}
    </style></head><body><p><span id="before">Before</span>
      <span class="grid" id="grid"><span class="row">
        <span id="lead">Lead</span>
        <span class="first" id="first">First <span class="inner" id="inner">Inner<img id="nested-picture" src="data:image/png;base64,{encoded}"/></span> badge</span>
        <span id="middle">Middle</span>
        <img id="picture" src="data:image/png;base64,{encoded}"/>
        <span class="second" id="second">Second badge</span>
        <span id="tail">Tail</span>
        <span class="cell" id="neighbor">Neighbor</span>
      </span></span> <span id="after">after</span>
    </p></body></html>"#
    );
    let source = crate::source::Source::parse(&html).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let first_element = element("first");
    let second_element = element("second");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let first_cell = flow
        .cell(first_element)
        .expect("first sibling has an anonymous cell");
    assert!(first_cell.anonymous);
    assert_eq!(flow.cell(second_element), Some(first_cell));

    let mut reader = specimen(
        Settings {
            inline_block_mode: crate::InlineBlockMode::BoxSizing,
            ..viewport()
        },
        Some(&html),
    );
    let (_, before) = rect(&reader, "before", "Before");
    let (_, lead) = rect(&reader, "lead", "Lead");
    let (_, first) = rect(&reader, "first", "First");
    let (_, inner) = rect(&reader, "inner", "Inner");
    let (_, middle) = rect(&reader, "middle", "Middle");
    let (_, second) = rect(&reader, "second", "Second");
    let (_, tail) = rect(&reader, "tail", "Tail");
    let (_, neighbor) = rect(&reader, "neighbor", "Neighbor");
    let (_, after) = rect(&reader, "after", "after");
    assert!(before.x + before.width < lead.x);
    assert!(lead.x + lead.width < first.x);
    assert!(
        first.y < inner.y || first.y == inner.y && first.x + first.width < inner.x,
        "first inline-block text must precede its nested child: first={first:?} inner={inner:?}"
    );
    assert!(inner.x + inner.width < middle.x && middle.x < second.x);
    let pixels = reader.capture(0).unwrap();
    if let Some(dir) = std::env::var_os("READER_CSS_TABLE_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("inline-css-table-atomic-siblings.png"),
            &pixels,
            1264,
            1606,
            image::ColorType::L8,
        )
        .unwrap();
    }
    let neighbor_follows_tail = if neighbor.y == tail.y {
        tail.x + tail.width < neighbor.x
    } else {
        neighbor.y > tail.y
    };
    assert!(second.x < tail.x, "second={second:?} tail={tail:?}");
    assert!(
        neighbor_follows_tail,
        "the explicit table cell follows the anonymous-cell content in source order: tail={tail:?} neighbor={neighbor:?}"
    );
    assert!(neighbor.x + neighbor.width < after.x);
    assert!(
        pixels.contains(&221),
        "first inline-block keeps its gray fill"
    );
    assert!(
        pixels.contains(&187),
        "nested inline-block keeps its gray fill"
    );
    assert!(
        pixels.contains(&170),
        "second inline-block keeps its independent fill"
    );
    let crate::Renderer::Parley(chapter) = &reader.renderer else {
        panic!("expected Parley layout");
    };
    assert_eq!(chapter.illustrations.len(), 2);
    // Illustration coordinates are local to the text column; selection
    // rectangles are already expressed in page coordinates.
    let image_column_origin = viewport().margin as i32;
    let nested_image_x = chapter.illustrations[0]
        .x
        .map(|x| x as i32 + image_column_origin)
        .expect("nested in-flow image is placed");
    let image_x = chapter.illustrations[1]
        .x
        .map(|x| x as i32 + image_column_origin)
        .expect("row in-flow image is placed");
    assert!(
        inner.x + inner.width <= nested_image_x,
        "inner={inner:?} nested image x={nested_image_x}"
    );
    assert!(nested_image_x < middle.x);
    assert!(middle.x + middle.width < image_x);
    // The selection range begins at the adjacent image anchor, so compare the
    // image origin with the first visible glyph rather than the selection box.
    let second_ink_x = i32::try_from(ink_left(&pixels, &second, 1264, 1606)).unwrap();
    assert!(
        image_x < second_ink_x,
        "row image x={image_x}, second ink x={second_ink_x}"
    );
}

#[test]
fn css_inline_table_honors_constrained_inline_block_width_and_minimum_precedence() {
    let html = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; box-sizing:border-box; width:180px; min-width:220px; max-width:200px; padding:10px; border:2px solid #000 }
    </style></head><body><p>
      <span class="grid"><span class="row">
        <span class="badge" id="badge">Badge</span>
        <span class="cell" id="neighbor">Neighbor</span>
      </span></span>
    </p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, badge) = rect(&reader, "badge", "Badge");
    let (_, neighbor) = rect(&reader, "neighbor", "Neighbor");
    assert!(
        neighbor.x - badge.x >= 200,
        "min-width takes precedence: badge x={}, neighbor x={}, delta={}, limitations={:?}",
        badge.x,
        neighbor.x,
        neighbor.x - badge.x,
        reader.layout_limitations()
    );
}

#[test]
fn css_inline_table_honors_constrained_inline_block_height_and_minimum_precedence() {
    let html = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        #host, #after { margin:0 }
        .badge { display:inline-block; box-sizing:border-box; height:70px; min-height:100px; max-height:80px; padding:8px 2px; border:2px solid #000; background:#ddd }
    </style></head><body>
      <p id="host"><span class="grid"><span class="row">
        <span class="badge" id="badge">Badge</span>
      </span></span></p>
      <p id="after">After</p>
    </body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, badge) = rect(&reader, "badge", "Badge");
    let (_, after) = rect(&reader, "after", "After");
    assert!(
        after.y - badge.y >= 80,
        "min-height takes precedence: badge y={}, after y={}, delta={}, limitations={:?}",
        badge.y,
        after.y,
        after.y - badge.y,
        reader.layout_limitations()
    );
}

#[test]
fn css_inline_table_renders_one_inline_block_inside_a_text_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; background:#ddd; padding:2px 4px; border:1px solid #000 }
    </style></head><body><p>
      <span class="grid" id="grid"><span class="row" id="row">RowLead
        <span class="badge" id="badge">InlineBadge</span> RowTail
        <span class="cell" id="neighbor">NeighborCell</span>
      </span></span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .expect("inline-table root");
    let row = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("row"))
        .expect("inline-table row");
    let badge = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("badge"))
        .expect("inline-block child");
    let neighbor = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("neighbor"))
        .expect("explicit cell");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    assert!(flow.has_repaired_css());
    let anonymous = flow
        .css_owner(badge)
        .and_then(|owner| flow.cell(owner))
        .expect("inline-block remains in the row's anonymous cell");
    let explicit = flow.cell(neighbor).expect("explicit cell remains after it");
    assert!(anonymous.anonymous);
    assert_eq!(anonymous.table, crate::table_layout::TableKey::Css(grid));
    assert_eq!(explicit.column, anonymous.column + 1);
    let before = source
        .blocks
        .iter()
        .enumerate()
        .find_map(|(block, source_block)| {
            source_block
                .flow_origins
                .source_text_spans_with_boundaries(&source_block.text)?
                .into_iter()
                .find_map(|(owner, bytes)| {
                    (owner == row && source_block.text.get(bytes.clone())?.contains("RowLead"))
                        .then(|| flow.css_text_cell(block, owner, &bytes))
                        .flatten()
                })
        })
        .expect("direct row text maps into the same anonymous cell");
    assert_eq!(before, anonymous);

    let mut reader = specimen(viewport(), Some(markup));
    let phrase_rect = |phrase: &str| {
        let start = reader
            .matches(phrase)
            .pop()
            .unwrap_or_else(|| panic!("missing text {phrase:?}"));
        let mut end = start.clone();
        end.offset += phrase.len();
        let selection = reader.select_range(&start, &end).unwrap();
        reader.selection_rects(reader.page_for(&start).unwrap(), &selection)[0]
    };
    let before = phrase_rect("RowLead");
    let badge = phrase_rect("InlineBadge");
    let after = phrase_rect("RowTail");
    let neighbor = phrase_rect("NeighborCell");
    assert!(before.x < badge.x);
    assert!(badge.x < after.x);
    assert!(after.x + after.width < neighbor.x);
    assert!(reader.capture(0).unwrap().contains(&221));
}

#[test]
fn css_inline_table_keeps_multiple_atomic_text_cell_children_in_one_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; background:#ddd; padding:2px 4px; border:1px solid #000 }
    </style></head><body><p>
      <span class="grid"><span class="row">RowLead
        <span class="badge">FirstBadge</span> middle
        <span class="badge">SecondBadge</span> RowTail
        <span class="cell">NeighborCell</span>
      </span></span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    assert!(flow.has_repaired_css());
    for text in ["FirstBadge", "SecondBadge", "RowLead", "middle", "RowTail"] {
        let block = source
            .blocks
            .iter()
            .find(|block| block.text.contains(text))
            .unwrap_or_else(|| panic!("missing source text {text:?}"));
        let block_index = source
            .blocks
            .iter()
            .position(|candidate| std::ptr::eq(candidate, block))
            .unwrap();
        let matched_spans: Vec<_> = block
            .flow_origins
            .source_text_spans_with_boundaries(&block.text)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, bytes)| {
                block
                    .text
                    .get(bytes.clone())
                    .is_some_and(|part| part.contains(text))
            })
            .collect();
        assert!(
            !matched_spans.is_empty()
                && matched_spans.iter().all(|(owner, bytes)| {
                    flow.css_text_cell(block_index, *owner, bytes).is_some()
                        || flow
                            .css_owner(*owner)
                            .and_then(|owner| flow.cell(owner))
                            .is_some()
                }),
            "{text:?} source spans map to their anonymous cell"
        );
    }
}

#[test]
fn inline_css_table_admits_top_level_outside_marker_cells() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        li { list-style-position:outside }
    </style></head><body>
      <p>Before <span class="grid" id="grid"><span class="row">
        <span class="cell"><ul><li>Entry</li></ul></span>
        <span class="cell">Second cell</span>
      </span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles)
        .expect("single-level outside-marker cell has bounded gutter geometry");
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    assert!(plan.grid(grid).is_some());
}

#[test]
fn inline_css_table_inside_one_paragraph_keeps_cell_ranges_and_host_text() {
    use crate::{book_style::BookStyle, parley_layout::note_inline};

    let markup = r#"<html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell; border:1px solid #555; padding:2px }
    </style></head><body>
      <p id="host">Before <span class="grid" id="grid"><span class="row"><span class="cell">Alpha<ruby>漢<rt>kan</rt></ruby><img src="../images/shore.png" width="72" height="48"/></span><span class="cell">Beta</span></span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        Settings::default(),
    )
    .unwrap();

    let fragment = fragments
        .values()
        .next()
        .expect("paragraph owns inline table");
    let table = fragment.table.as_ref().expect("table geometry is retained");
    assert_eq!(table.cells.len(), 2);
    let cell_text: Vec<_> = table
        .cells
        .iter()
        .map(|(_, range, _)| &fragment.layout.text[range.clone()])
        .collect();
    assert!(cell_text[0].starts_with("Alpha"));
    assert!(cell_text[1].contains("Beta"));
    assert_eq!(fragment.images.len(), 1);
    assert_eq!(fragment.ruby.len(), 1);
    assert!(fragment.layout.text.starts_with("Before "));
    assert!(fragment.layout.text.ends_with(" after."));
}

#[test]
fn inline_css_table_maps_generated_text_owned_by_a_cell() {
    use crate::{book_style::BookStyle, parley_layout::note_inline};

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .label::before { content:"Label "; }
    </style></head><body>
      <p id="host">Before <span class="grid" id="grid"><span class="row"><span class="cell"><span class="label">Alpha</span></span><span class="cell">Beta</span></span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        Settings::default(),
    )
    .unwrap();

    let fragment = fragments
        .values()
        .next()
        .expect("paragraph owns inline table");
    let table = fragment.table.as_ref().expect("table geometry is retained");
    assert_eq!(table.cells.len(), 2);
    let first = &fragment.layout.text[table.cells[0].1.clone()];
    let second = &fragment.layout.text[table.cells[1].1.clone()];
    assert!(first.starts_with("Label Alpha"), "first cell: {first:?}");
    assert!(second.contains("Beta"), "second cell: {second:?}");
    assert!(fragment.layout.text.starts_with("Before "));
    assert!(fragment.layout.text.ends_with(" after."));
}

#[test]
fn inline_css_table_carries_outside_markers_as_cell_metadata() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        li { list-style-position:outside }
    </style></head><body>
      <div class="grid" id="grid"><div class="row">
        <div class="cell"><ol><li>First entry<ul><li>Nested one</li><li>Nested two</li></ul></li><li>Second entry</li></ol></div>
        <div class="cell">Second cell</div>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = crate::parley_layout::note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        crate::Settings::default(),
    )
    .unwrap();

    let fragment = fragments.values().next().expect("inline table is composed");
    let table = fragment.table.as_ref().expect("table geometry is retained");
    assert_eq!(table.markers.len(), 4);
    assert_eq!(table.markers[0].label, "1.");
    assert_eq!(table.markers[0].depth, 1);
    assert_eq!(table.markers[1].depth, 2);
    assert_eq!(table.markers[2].depth, 2);
    assert_eq!(table.markers[3].label, "2.");
    assert_eq!(table.markers[3].depth, 1);
    assert!(!fragment.layout.text.contains("1.\u{a0}"));
    assert!(!fragment.layout.text.contains("2.\u{a0}"));
}

#[test]
fn inline_css_table_keeps_outside_markers_beyond_sixty_four_levels() {
    use crate::book_style::BookStyle;

    let mut nested_list = String::new();
    for depth in 1..=70 {
        nested_list.push_str(&format!("<ul><li>Level {depth}"));
    }
    for _ in 0..70 {
        nested_list.push_str("</li></ul>");
    }
    let markup = format!(
        r#"<html><head><style>
            .grid {{ display:inline-table }} .row {{ display:table-row }}
            .cell {{ display:table-cell }} li {{ list-style-position:outside; font-size:4px }}
            ul {{ font-size:4px; margin:0; padding:0 }}
        </style></head><body>
          <div class="grid"><div class="row"><div class="cell">{nested_list}</div></div></div>
        </body></html>"#
    );
    let source = crate::source::Source::parse(&markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = crate::parley_layout::note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        crate::Settings::default(),
    )
    .unwrap();

    let fragment = fragments
        .values()
        .next()
        .expect("deep inline list is composed");
    let table = fragment.table.as_ref().expect("table geometry is retained");
    assert_eq!(table.markers.len(), 70);
    assert_eq!(table.markers.first().unwrap().depth, 1);
    assert_eq!(table.markers.last().unwrap().depth, 70);
}

#[test]
fn inline_css_table_carries_cell_image_and_ruby_into_the_joined_layout() {
    use crate::{book_style::BookStyle, parley_layout::note_inline};

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <p>Before <span class="grid" id="grid"><span class="row">
        <span class="cell">Read <ruby>漢<rt>kan</rt></ruby>
          <img src="../images/shore.png" width="72" height="48"/>
        </span>
        <span class="cell">Next cell</span>
      </span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        Settings::default(),
    )
    .unwrap();
    let fragment = fragments.values().next().expect("inline table is joined");
    assert_eq!(fragment.images.len(), 1);
    assert_eq!(fragment.ruby.len(), 1);
    assert!(fragment.table.is_some());
}

#[test]
fn constrained_inline_block_in_css_table_preserves_ruby_for_bounded_dimensions() {
    use crate::{book_style::BookStyle, parley_layout::note_inline};

    let markup = r#"<html><head><style>
        .grid { display:inline-table } .row { display:table-row }
        .cell { display:table-cell }
        .badge { display:inline-block; width:160px; min-width:120px; max-width:200px; height:120px; min-height:140px; max-height:130px }
    </style></head><body>
      <p>Before <span class="grid" id="grid"><span class="row">
        <span class="badge" id="badge"><ruby>Harbor<rt>harbor note</rt></ruby></span>
        <span class="cell">Next cell</span>
      </span></span> after.</p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow = crate::flow_view::ChapterFlow::from_styles(&source, &styles).unwrap();
    let table_flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let fragments = note_inline::inline_table_runs(
        &source,
        &styles,
        &flow,
        &table_flow,
        &std::collections::BTreeMap::new(),
        None,
        600,
        Settings::default(),
    )
    .unwrap();
    let fragment = fragments
        .values()
        .next()
        .expect("a width-constrained ruby cell remains in inline flow");
    assert_eq!(fragment.ruby.len(), 1);
    assert!(fragment.table.is_some());
}

#[test]
fn reconstructed_css_table_keeps_ruby_owned_by_a_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table } .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="grid"><div class="row">
        <div class="cell" id="ruby-cell"><ruby>漢<rt>character</rt></ruby></div>
        <div class="cell" id="next-cell">Next</div>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let ruby_block = source
        .blocks
        .iter()
        .find(|block| !block.ruby.is_empty())
        .expect("ruby text remains in a canonical block");
    assert_eq!(ruby_block.ruby.len(), 1);

    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    let ruby_cell = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("ruby-cell"))
        .unwrap();
    let plan = super::CssTables::plan(&source, &styles)
        .expect("the CSS table with cell-owned ruby remains eligible");
    assert!(plan.grid(grid).is_some());
    assert!(plan.cells().any(|(element, _)| element == ruby_cell));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    assert!(flow.block_cell(ruby_block).is_some());
}

#[test]
fn reconstructed_css_table_retains_declared_empty_columns() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table } .row { display:table-row }
        .cell { display:table-cell }
        .columns { width:30% }
    </style></head><body>
      <div class="grid" id="grid"><colgroup class="columns" id="columns" span="3"></colgroup>
        <div class="row"><div class="cell" id="only">Only</div></div>
      </div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    let columns = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("columns"))
        .unwrap();
    let cell = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("only"))
        .unwrap();

    let plan = super::CssTables::plan(&source, &styles)
        .expect("the declared empty columns remain part of the computed grid");
    assert_eq!(
        plan.cells()
            .find(|(element, _)| *element == cell)
            .unwrap()
            .1
            .columns,
        3
    );
    let hints = plan.column_styles(grid).expect("column-group span hints");
    assert_eq!(hints.len(), 3);
    assert!(
        hints
            .iter()
            .all(|hint| hint.group_elements.as_slice() == &[columns])
    );

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| {
            let width = u32::try_from(block.text.len()).unwrap_or(0) * 8;
            (width, width)
        },
    );
    let table = widths.get_mut(&grid).unwrap();
    table.resolve_css(600, false);
    let (track_count, track_widths) = table.inline_track_widths().unwrap();
    assert_eq!(track_count, 3);
    assert!(track_widths[1] > 0 && track_widths[2] > 0);
}

#[test]
fn nested_css_column_groups_retain_each_ancestor_on_descendant_tracks() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table }
        .outer { display:table-column-group; width:40% }
        .inner { display:table-column-group; width:20% }
        .column { display:table-column }
        .row { display:table-row } .cell { display:table-cell }
    </style></head><body>
        <div class="grid" id="grid">
          <div class="outer" id="outer"><div class="inner" id="inner">
            <div class="column" id="first-column"></div>
            <div class="column" id="second-column"></div>
          </div><div class="column" id="third-column"></div></div>
          <div class="row"><div class="cell">One</div><div class="cell">Two</div>
            <div class="cell">Three</div></div>
        </div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let find = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap()
    };
    let hints = plan.column_styles(find("grid")).unwrap();
    let outer = find("outer");
    let inner = find("inner");

    assert_eq!(hints.len(), 3);
    assert_eq!(hints[0].element, Some(find("first-column")));
    assert_eq!(hints[1].element, Some(find("second-column")));
    assert_eq!(hints[2].element, Some(find("third-column")));
    assert_eq!(hints[0].group_elements.as_slice(), &[inner, outer]);
    assert_eq!(hints[1].group_elements.as_slice(), &[inner, outer]);
    assert_eq!(hints[2].group_elements.as_slice(), &[outer]);
}

#[test]
fn nested_css_table_root_keeps_both_grids_and_reserves_parent_track_width() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="outer"><div class="row"><div class="cell" id="outer-left">
        <div class="grid" id="inner"><div class="row">
          <div class="cell" id="inner-east">East</div>
          <div class="cell" id="inner-west">West</div>
        </div></div>
      </div><div class="cell" id="outer-right">Outside inner table.</div></div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let find = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap()
    };
    let outer = find("outer");
    let inner = find("inner");
    let east = find("inner-east");
    let west = find("inner-west");

    assert!(
        plan.grid(outer).is_some(),
        "the containing table keeps its grid"
    );
    assert!(
        plan.grid(inner).is_some(),
        "the nested CSS table still receives its independent grid"
    );
    assert_eq!(plan.owner(east), Some(east));
    assert_eq!(plan.owner(west), Some(west));
    let cell = |element| {
        plan.cells()
            .find(|(candidate, _)| *candidate == element)
            .unwrap()
            .1
    };
    assert_eq!(cell(east).table, crate::table_layout::TableKey::Css(inner));
    assert_eq!(cell(west).table, crate::table_layout::TableKey::Css(inner));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| {
            let width = u32::try_from(block.text.len()).unwrap_or(0) * 8;
            (width, width)
        },
    );
    for key in [outer, inner] {
        let table = widths.get_mut(&key).unwrap();
        table.resolve_css(600, true);
        assert!(table.inline_track_widths().is_some());
    }
    let outer = widths.get_mut(&outer).unwrap();
    let (_, tracks) = outer.inline_track_widths().unwrap();
    assert!(
        tracks[0] >= 64,
        "the empty parent cell inherits the nested grid's intrinsic width"
    );
}

#[test]
fn nested_css_caption_text_contributes_to_its_parent_cell_width() {
    use crate::book_style::BookStyle;

    const CAPTION: &str = "A nested table caption wider than its two cells";
    let markup = format!(
        r#"<html><head><style>
            .grid {{ display:table }}
            .row {{ display:table-row }}
            .cell {{ display:table-cell }}
            .caption {{ display:table-caption }}
        </style></head><body>
          <div class="grid" id="outer"><div class="row">
            <div class="cell" id="outer-left">
              <div class="grid" id="inner">
                <div class="caption" id="inner-caption">{CAPTION}</div>
                <div class="row"><div class="cell">A</div><div class="cell">B</div></div>
              </div>
            </div>
            <div class="cell">Right column</div>
          </div></div>
        </body></html>"#
    );
    let source = crate::source::Source::parse(&markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let find = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap()
    };
    let outer = find("outer");
    let inner = find("inner");
    let outer_left = find("outer-left");
    assert!(plan.grid(outer).is_some());
    assert!(plan.grid(inner).is_some());
    assert_eq!(plan.owner(find("inner-caption")), Some(outer_left));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| {
            let width = u32::try_from(block.text.len()).unwrap_or(0) * 8;
            (width, width)
        },
    );
    let table = widths.get_mut(&outer).unwrap();
    table.resolve_css(600, true);
    let (_, tracks) = table.inline_track_widths().unwrap();
    assert!(tracks[0] >= CAPTION.len() as u32 * 8);
}

#[test]
fn nested_css_inline_table_keeps_parent_grid_and_contributes_its_minimum_width() {
    use crate::book_style::BookStyle;

    const CONTENT: &str = "extraordinarilywideword";
    let markup = format!(
        r#"<html><head><style>
            .grid {{ display:table }}
            .row {{ display:table-row }}
            .cell {{ display:table-cell }}
            .inline-grid {{ display:inline-table }}
        </style></head><body>
          <div class="grid" id="outer"><div class="row">
            <div class="cell" id="outer-left">
              <div class="inline-grid" id="inner">
                <div class="row"><div class="cell">{CONTENT}</div><div class="cell">B</div></div>
              </div>
            </div>
            <div class="cell">Right column</div>
          </div></div>
        </body></html>"#
    );
    let source = crate::source::Source::parse(&markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let find = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap()
    };
    let outer = find("outer");
    let inner = find("inner");
    assert!(plan.grid(outer).is_some());
    assert!(plan.grid(inner).is_some());

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| {
            let width = u32::try_from(block.text.len()).unwrap_or(0) * 8;
            (width, width)
        },
    );
    let table = widths.get_mut(&outer).unwrap();
    table.resolve_css(600, true);
    let (_, tracks) = table.inline_track_widths().unwrap();
    assert!(tracks[0] >= CONTENT.len() as u32 * 8);
}

#[test]
fn css_caption_separates_anonymous_rows_at_the_table_root() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table }
        .cell { display:table-cell }
        .caption { display:table-caption }
    </style></head><body>
      <div class="grid" id="grid">
        <div class="cell" id="north">North</div>
        <div class="cell" id="south">South</div>
        <div class="caption" id="caption">Caption</div>
        <div class="cell" id="east">East</div>
        <div class="cell" id="west">West</div>
      </div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let cell = |id: &str| {
        let element = source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap();
        plan.cells()
            .find(|(candidate, _)| *candidate == element)
            .unwrap()
            .1
    };

    let north = cell("north");
    let south = cell("south");
    let east = cell("east");
    let west = cell("west");
    assert_eq!(north.row, 0);
    assert_eq!(south.row, 0);
    assert_eq!(east.row, 1);
    assert_eq!(west.row, 1);
    assert_eq!(north.columns, 2);
    assert_eq!(east.columns, 2);
}

#[test]
fn explicit_css_table_repair_keeps_bounded_image_only_cells() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid"><div class="row">
        <div class="cell"><p><img src="../images/shore.png" width="72" height="48"/></p></div>
        <div class="cell">A caption</div>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let image_block = source
        .blocks
        .iter()
        .find(|block| !block.images.is_empty())
        .unwrap();
    assert!(
        image_block.text.trim().is_empty(),
        "image-only block text={:?}",
        image_block.text
    );

    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let image_cell = source
        .elements
        .iter()
        .position(|element| {
            element
                .classes
                .split_ascii_whitespace()
                .any(|class| class == "cell")
        })
        .unwrap();

    assert_eq!(plan.cells().count(), 2);
    assert!(plan.cells().any(|(element, _)| element == image_cell));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| (0, u32::try_from(block.text.len()).unwrap_or(0) * 8),
    );
    let grid = source
        .elements
        .iter()
        .position(|element| {
            element
                .classes
                .split_ascii_whitespace()
                .any(|class| class == "grid")
        })
        .unwrap();
    let tracks = widths.get_mut(&grid).unwrap();
    tracks.resolve_css(600, false);
    let (_, track_widths) = tracks.inline_track_widths().unwrap();
    let cell = flow.cell(image_cell).unwrap();
    assert!(
        track_widths[usize::from(cell.column)] >= 72,
        "image-only cell track is too narrow: tracks={track_widths:?}, cell={cell:?}"
    );
}

#[test]
fn repaired_css_table_keeps_sized_inline_images_inside_text_cells() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:table } .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="grid"><div class="row">
        <div class="cell" id="illustrated"><p>Read the map <img src="../images/shore.png" width="72" height="48"/> before departure.</p></div>
        <div class="cell">A second table cell.</div>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let image_block = source
        .blocks
        .iter()
        .find(|block| !block.images.is_empty())
        .unwrap();
    assert!(!image_block.text.is_empty());

    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    assert!(crate::table_widths::simple_sized_inline_images(
        image_block,
        &styles
    ));
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    let image_cell = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("illustrated"))
        .unwrap();
    assert!(plan.grid(grid).is_some());
    assert!(plan.cells().any(|(element, _)| element == image_cell));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| (0, u32::try_from(block.text.len()).unwrap_or(0) * 8),
    );
    let tracks = widths.get_mut(&grid).unwrap();
    tracks.resolve_css(600, false);
    let (_, track_widths) = tracks.inline_track_widths().unwrap();
    let cell = flow.cell(image_cell).unwrap();
    let text_demand = u32::try_from(image_block.text.len()).unwrap() * 8;
    assert!(track_widths[usize::from(cell.column)] >= text_demand + 72);
}

#[test]
fn explicit_css_inline_table_repair_keeps_bounded_image_only_cells() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <p>Before
        <span class="grid" id="grid"><span class="row">
          <span class="cell" id="picture"><span><img src="../images/shore.png" width="72" height="48"/></span></span>
          <span class="cell">A caption</span>
        </span></span>
        after.
      </p>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let image_block = source
        .blocks
        .iter()
        .find(|block| !block.images.is_empty())
        .unwrap();
    assert_eq!(image_block.images.len(), 1);

    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let plan = super::CssTables::plan(&source, &styles).unwrap();
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    let image_cell = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("picture"))
        .unwrap();
    assert!(plan.grid(grid).is_some());
    assert!(plan.cells().any(|(element, _)| element == image_cell));

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let mut widths = crate::table_widths::TableWidths::collect_css(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block| (0, u32::try_from(block.text.len()).unwrap_or(0) * 8),
    );
    let tracks = widths.get_mut(&grid).unwrap();
    tracks.resolve_css(600, false);
    let (_, track_widths) = tracks.inline_track_widths().unwrap();
    let cell = flow.cell(image_cell).unwrap();
    assert!(track_widths[usize::from(cell.column)] >= 72);
}

fn specimen(settings: Settings, excerpt: Option<&str>) -> Probe {
    let book = Book::open(&crate::test_fixture("render-css-tables.epub")).unwrap();
    let font = crate::test_fixture("fonts/NotoSans-Regular.ttf");
    Probe::from_book_content(
        book,
        Engine::Parley,
        &[font],
        settings,
        0,
        excerpt.map(str::to_owned),
    )
    .unwrap()
}

fn viewport() -> Settings {
    Settings {
        width: 1264,
        height: 1606,
        margin: 54,
        render_dpi: 96,
        font_size: 40.0,
        ..Settings::default()
    }
}

fn rect(probe: &Probe, id: &str, word: &str) -> (usize, HighlightRect) {
    let start = probe.fragment(id).unwrap();
    let mut end = start.clone();
    end.offset += word.len();
    let selection = probe.select_range(&start, &end).unwrap();
    assert_eq!(selection.text, word);
    let page = probe.page_for(&start).unwrap();
    let bounds = probe.selection_rects(page, &selection)[0];
    let x = (bounds.x + bounds.width / 2) as f32;
    let y = (bounds.y + bounds.height / 2) as f32;
    let hit = probe
        .word_at(page, x, y)
        .unwrap_or_else(|| panic!("no word hit for fragment #{id} at ({x}, {y})"));
    assert_eq!(
        hit.text, word,
        "word hit for fragment #{id}; rect={bounds:?}, tap=({x:.1}, {y:.1}), target={selection:?}, hit={hit:?}"
    );
    assert_eq!(
        probe.text_position_at(page, x, y).unwrap().block,
        start.block
    );
    (page, bounds)
}

fn ink_bottom(pixels: &[u8], rect: HighlightRect, width: usize, height: usize) -> usize {
    let x = usize::try_from(rect.x).unwrap();
    let x_end = x.saturating_add(rect.width as usize).min(width);
    let y = usize::try_from(rect.y).unwrap();
    let y_end = y.saturating_add(rect.height as usize).min(height);
    (y..y_end)
        .rev()
        .find(|&row| (x..x_end).any(|column| pixels[row * width + column] < 160))
        .expect("selected text has visible ink")
}

fn ink_left(pixels: &[u8], rect: &HighlightRect, width: usize, height: usize) -> usize {
    let x = usize::try_from(rect.x).unwrap();
    let x_end = x.saturating_add(rect.width as usize).min(width);
    let y = usize::try_from(rect.y).unwrap();
    let y_end = y.saturating_add(rect.height as usize).min(height);
    (x..x_end)
        .find(|&column| (y..y_end).any(|row| pixels[row * width + column] < 160))
        .expect("selected text has visible ink")
}

fn assert_ink_baseline(pixels: &[u8], rect: &HighlightRect, baseline: usize, label: &str) {
    assert_ink_baseline_with_tolerance(pixels, rect, baseline, label, 1);
}

fn assert_ink_baseline_with_tolerance(
    pixels: &[u8],
    rect: &HighlightRect,
    baseline: usize,
    label: &str,
    tolerance: usize,
) {
    let actual = ink_bottom(pixels, rect.clone(), 1264, 1606);
    assert!(
        actual.abs_diff(baseline) <= tolerance,
        "{label} ink bottom {actual} differs from shared baseline {baseline}; rect={rect:?}"
    );
}

fn pair(probe: &Probe, first: &str, second: &str, x: i32) -> i32 {
    let (p1, left) = rect(probe, &first.to_lowercase(), first);
    let (p2, right) = rect(probe, &second.to_lowercase(), second);
    assert_eq!(p1, p2);
    assert_eq!(left.y, right.y, "{first}/{second}");
    assert_eq!(left.x, 64, "{first}");
    assert!(
        (right.x - x).abs() <= 1,
        "{second}: {} expected {x}",
        right.x
    );
    right.y
}

#[test]
fn repair_css_tables_keeps_source_selection_and_widths_across_modes() {
    let settings = viewport();
    let ordinary = specimen(settings, None);
    let (_, pier) = rect(&ordinary, "pier", "Pier");
    let (_, buoy) = rect(&ordinary, "buoy", "Buoy");
    assert_eq!(pier.y, buoy.y, "CSS cell roles form a grid in Reader mode");
    assert!(pier.x < buoy.x);
    let old = ordinary.fragment("buoy").unwrap();
    let mut end = old.clone();
    end.offset += "Buoy".len();
    let quote = ordinary.select_range(&old, &end).unwrap();

    for (mode, width, right_x) in [
        ("flat", BlockWidthMode::Ignore, 642),
        ("web", BlockWidthMode::PublisherWithConstraints, 469),
    ] {
        let mut repaired = specimen(
            Settings {
                repair_css_tables: true,
                block_width: width,
                ..settings
            },
            None,
        );
        assert_eq!(repaired.page_count(), 1);
        assert_eq!(repaired.fragment("buoy"), Some(old.clone()));
        assert_eq!(repaired.select_range(&old, &end).unwrap(), quote);
        let first = pair(&repaired, "Pier", "Buoy", right_x);
        let grouped = pair(&repaired, "North", "South", right_x);
        let orphan_first = pair(&repaired, "Light", "Dark", 642);
        let orphan_second = pair(&repaired, "Sand", "Rock", 642);
        let split = pair(&repaired, "Rope", "Mast", right_x);
        let (_, ebb) = rect(&repaired, "ebb", "Ebb");
        let (_, flood) = rect(&repaired, "flood", "Flood");
        let (_, watch) = rect(&repaired, "watch", "Watch");
        let (_, dawn) = rect(&repaired, "dawn", "Dawn");
        assert_eq!(ebb.y, flood.y);
        assert!(
            (130..165).contains(&flood.x),
            "intrinsic column: {}",
            flood.x
        );
        assert!(first < grouped && grouped < ebb.y);
        assert!(ebb.y < orphan_first && orphan_first < orphan_second);
        assert!(
            orphan_second < watch.y
                && (watch.y < dawn.y || watch.y == dawn.y && watch.x < dawn.x)
                && dawn.y < split,
            "source blocks must remain in document order: orphan_second={orphan_second}, watch={}, dawn={}, split={split}",
            watch.y,
            dawn.y
        );
        assert!(repaired.matches("Hidden").is_empty());
        let (page, held) = rect(&repaired, "buoy", "Buoy");
        let x = (held.x + held.width / 2) as f32;
        let y = (held.y + held.height / 2) as f32;
        assert_eq!(
            repaired.link_at(page, x, y).unwrap().fragment.as_deref(),
            Some("after")
        );
        let pixels = repaired.capture(0).unwrap();
        assert!(pixels.contains(&187));
        assert!(pixels.contains(&221));
        if let Some(dir) = std::env::var_os("READER_CSS_TABLE_CAPTURES") {
            let output =
                std::path::Path::new(&dir).join(format!("render-css-tables-reader-{mode}.png"));
            image::save_buffer(
                output,
                &pixels,
                settings.width,
                settings.height,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
}

#[test]
fn inline_table_stays_on_the_surrounding_text_baseline() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        #merged { border-bottom:3px solid #000 }
        #right { border-bottom:1px solid #000 }
        #lower-first { border-top:1px solid #000 }
        #lower-middle { border-top:3px solid #000 }
        </style></head><body><p><span id="before">Before</span>
        <table class="inline"><tr><td id="first"><span>Pier</span></td>
        <td id="second"><span>Boat</span></td></tr></table>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "Before");
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, second) = rect(&reader, "second", "Boat");
    let (_, after) = rect(&reader, "after", "After");
    let pixels = reader.capture(0).unwrap();
    let ink_bottom = |rect: HighlightRect| {
        let x = usize::try_from(rect.x).unwrap();
        let x_end = x.saturating_add(rect.width as usize).min(1264);
        let y = usize::try_from(rect.y).unwrap();
        let y_end = y.saturating_add(rect.height as usize).min(1606);
        (y..y_end)
            .rev()
            .find(|&row| (x..x_end).any(|column| pixels[row * 1264 + column] < 160))
            .expect("selected text has visible ink")
    };
    let baseline = ink_bottom(first);
    assert!(ink_bottom(before).abs_diff(baseline) <= 1);
    assert!(ink_bottom(second).abs_diff(baseline) <= 1);
    assert!(ink_bottom(after).abs_diff(baseline) <= 1);
    assert!(before.x < first.x && first.x < second.x && second.x < after.x);
}

#[test]
fn inline_table_root_padding_insets_tracks_and_preserves_baseline() {
    let html = r#"
        <html><body><p><span id="before">Before</span>
        <table style="display:inline-table; border-collapse:separate; border-spacing:0; border:2px solid #555; padding:8px 12px; background-color:#ddd">
        <tr><td id="first">East</td><td id="second">West</td></tr></table>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "Before");
    let (_, first) = rect(&reader, "first", "East");
    let (_, second) = rect(&reader, "second", "West");
    let (_, after) = rect(&reader, "after", "After");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &second, baseline, "second");
    let surrounding_baseline = ink_bottom(&pixels, before.clone(), 1264, 1606);
    assert_ink_baseline(&pixels, &after, surrounding_baseline, "after");
    assert_ink_baseline(&pixels, &after, baseline, "after");
    assert!(
        first.x > before.x + before.width + 10,
        "root border and padding inset the tracks"
    );
}

#[test]
fn collapsed_css_inline_table_ignores_table_owned_padding() {
    let html = |padding: &str| {
        format!(
            r#"<html><head><style>
            .grid {{ display:inline-table; border-collapse:collapse; {padding} }}
            .row {{ display:table-row }} .cell {{ display:table-cell }}
            </style></head><body><p><span id="before">Before</span>
            <div class="grid"><div class="row"><div class="cell" id="first">East</div>
            <div class="cell" id="second">West</div></div></div>
            <span id="after">After</span></p></body></html>"#
        )
    };
    let settings = Settings {
        repair_css_tables: true,
        ..viewport()
    };
    let plain = specimen(settings, Some(&html("")));
    let padded = specimen(settings, Some(&html("padding:30px")));
    for (id, word) in [("first", "East"), ("second", "West"), ("after", "After")] {
        assert_eq!(rect(&plain, id, word).1, rect(&padded, id, word).1);
    }
}

#[test]
fn inline_table_margins_expand_coflow_and_keep_the_cell_baseline() {
    let html = |margin: &str| {
        format!(
            r#"<html><head><style>td {{ vertical-align:baseline }}</style></head><body><span id="before">H </span><span style="color:#fff">..............</span>
            <table style="display:inline-table; border-collapse:separate; border-spacing:0; border:2px solid #555; padding:8px 12px; {margin}">
            <tr><td id="first">H</td><td id="second">H</td></tr></table>
            <span id="after">H</span></body></html>"#
        )
    };
    let plain = specimen(viewport(), Some(&html("")));
    let mut margined = specimen(viewport(), Some(&html("margin:6px 16px")));
    let (_, before) = rect(&margined, "before", "H");
    let (_, first) = rect(&margined, "first", "H");
    let (_, second) = rect(&margined, "second", "H");
    let (_, after) = rect(&margined, "after", "H");
    let pixels = margined.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &second, baseline, "second");
    let surrounding_baseline = ink_bottom(&pixels, before.clone(), 1264, 1606);
    assert_ink_baseline(&pixels, &after, surrounding_baseline, "after");
    assert_eq!(
        rect(&margined, "first", "H").1.x - rect(&plain, "first", "H").1.x,
        16
    );
    assert_eq!(
        rect(&margined, "after", "H").1.x - rect(&plain, "after", "H").1.x,
        32
    );
}

#[test]
fn inline_table_negative_margins_reduce_advance_and_keep_the_cell_baseline() {
    let html = |margin: &str| {
        format!(
            r#"<html><head><style>td {{ vertical-align:baseline }}</style></head><body><span id="before">H </span><span style="color:#fff">..............</span>
            <table style="display:inline-table; border-collapse:separate; border-spacing:0; border:2px solid #555; padding:8px 12px; {margin}">
            <tr><td id="first">H</td><td id="second">H</td></tr></table>
            <span id="after">H</span></body></html>"#
        )
    };
    let plain = specimen(viewport(), Some(&html("")));
    let mut overlapping = specimen(viewport(), Some(&html("margin:-6px -16px")));
    let (_, before) = rect(&overlapping, "before", "H");
    let (_, first) = rect(&overlapping, "first", "H");
    let (_, second) = rect(&overlapping, "second", "H");
    let (_, after) = rect(&overlapping, "after", "H");
    let pixels = overlapping.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &second, baseline, "second");
    let surrounding_baseline = ink_bottom(&pixels, before.clone(), 1264, 1606);
    // The negatively margined table overlaps the selection rectangle for the
    // following H. Start within the glyph, past the table's 2 px right border
    // (whole-pixel advances can put it 10 px into the H's box), so the border
    // cannot be mistaken for text ink.
    let after_glyph = HighlightRect {
        x: after.x + 12,
        y: after.y,
        width: after.width.saturating_sub(12),
        height: after.height,
    };
    assert_ink_baseline(&pixels, &after_glyph, surrounding_baseline, "after");
    assert_eq!(first.x - rect(&plain, "first", "H").1.x, -16);
    assert_eq!(after.x - rect(&plain, "after", "H").1.x, -32);
}

#[test]
fn rtl_native_inline_table_maps_source_columns_to_physical_tracks() {
    let html = r#"
        <html><head><style>td { vertical-align:baseline }</style></head><body>
        <table class="inline" style="display:inline-table; direction:rtl; border-collapse:collapse">
        <tr><td id="first">H</td><td id="second">H</td></tr></table>
        </body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, first) = rect(&reader, "first", "H");
    let (_, second) = rect(&reader, "second", "H");
    let pixels = reader.capture(0).unwrap();
    if let Some(dir) = std::env::var_os("READER_CSS_TABLE_SCREENS") {
        image::save_buffer(
            std::path::PathBuf::from(dir).join("rtl-native-inline-table-baseline.png"),
            &pixels,
            1264,
            1606,
            image::ColorType::L8,
        )
        .unwrap();
    }
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &second, baseline, "second");
    assert!(
        second.x < first.x,
        "RTL maps later source columns to the left physical track: first={first:?} second={second:?}"
    );
}

#[test]
fn css_inline_table_stays_on_the_surrounding_text_baseline() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        #merged { border-bottom:3px solid #000 }
        #right { border-bottom:1px solid #000 }
        #lower-first { border-top:1px solid #000 }
        #lower-middle { border-top:3px solid #000 }
        </style></head><body><p><span id="before">Before</span>
        <div class="grid"><div class="row"><div class="cell" id="first">Pier</div>
        <div class="cell" id="second">Buoy</div></div></div>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "Before");
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, second) = rect(&reader, "second", "Buoy");
    let (_, after) = rect(&reader, "after", "After");
    assert_eq!(
        before.y, first.y,
        "the CSS inline table shares its host line"
    );
    assert_eq!(
        first.y, second.y,
        "single-row CSS cells share the table baseline"
    );
    assert_eq!(
        second.y, after.y,
        "following text resumes after the CSS table object"
    );
    assert!(before.x < first.x && first.x < second.x && second.x < after.x);
}

#[test]
fn rtl_css_inline_table_maps_source_columns_to_physical_tracks() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; direction:rtl; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><p><span id="before">Before</span>
        <div class="grid"><div class="row"><div class="cell" id="first"><p style="direction:ltr">East</p></div>
        <div class="cell" id="second"><p style="direction:ltr">West</p></div></div></div>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "Before");
    let (_, first) = rect(&reader, "first", "East");
    let (_, second) = rect(&reader, "second", "West");
    let (_, after) = rect(&reader, "after", "After");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &second, baseline, "second");
    assert_ink_baseline(&pixels, &after, baseline, "after");
    assert!(before.x < second.x && second.x < first.x && first.x < after.x);
}

#[test]
fn css_inline_cells_use_their_computed_owner_style_for_descendant_blocks() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .cell { display:table-cell; padding:6px; border:2px solid #000; background-color:#ddd }
        </style></head><body><p><span id="before">g</span>
        <div class="grid"><div class="row">
        <span class="cell"><p id="first">g</p></span>
        <span class="cell"><p id="second">g</p></span>
        </div></div><span id="after">g</span></p></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "g");
    let (_, first) = rect(&reader, "first", "g");
    let (_, second) = rect(&reader, "second", "g");
    let (_, after) = rect(&reader, "after", "g");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, first, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &second, baseline, "second");
    assert_ink_baseline(&pixels, &after, baseline, "after");
    assert!(before.x < first.x && first.x < second.x && second.x < after.x);
    assert!(first.x > 64, "cell padding and border inset the text");
}

#[test]
fn inline_table_supports_multiline_cells_and_uses_the_final_baseline() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        td { vertical-align:baseline }
        </style></head><body><span id="before">H </span><span style="color:#fff">..............</span>
        <table class="inline"><tr>
        <td><span id="first">H</span><br/><span id="last">H</span></td>
        <td id="neighbor">H</td>
        </tr></table><span id="after">H</span></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, first) = rect(&reader, "first", "H");
    let (_, last) = rect(&reader, "last", "H");
    let (_, neighbor) = rect(&reader, "neighbor", "H");
    let (_, before) = rect(&reader, "before", "H");
    let (_, after) = rect(&reader, "after", "H");
    let pixels = reader.capture(0).unwrap();
    let first_baseline = ink_bottom(&pixels, first, 1264, 1606);
    let baseline = ink_bottom(&pixels, last, 1264, 1606);
    assert!(
        first_baseline < baseline,
        "the hard break stays inside its cell"
    );
    assert_ink_baseline(&pixels, &neighbor, baseline, "neighbor");
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
}

#[test]
fn native_inline_table_supports_multiple_source_blocks_per_cell() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        td { vertical-align:baseline }
        </style></head><body><span id="before">H </span><span style="color:#fff">..............</span>
        <table class="inline"><tr>
        <td><p id="first">H</p><p id="last">H</p></td>
        <td><p id="neighbor">H</p></td>
        </tr></table><span id="after">H</span></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "H");
    let (_, first) = rect(&reader, "first", "H");
    let (_, last) = rect(&reader, "last", "H");
    let (_, neighbor) = rect(&reader, "neighbor", "H");
    let (_, after) = rect(&reader, "after", "H");
    let pixels = reader.capture(0).unwrap();
    let first_baseline = ink_bottom(&pixels, first, 1264, 1606);
    let baseline = ink_bottom(&pixels, last, 1264, 1606);
    assert!(
        first_baseline < baseline,
        "separate cell blocks remain separate lines"
    );
    assert_ink_baseline(&pixels, &neighbor, baseline, "neighbor");
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
}

#[test]
fn css_inline_table_supports_multiple_source_blocks_per_cell() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell; vertical-align:baseline }
        </style></head><body><span id="before">H </span><span style="color:#fff">..............</span>
        <span class="grid"><span class="row">
        <span class="cell"><p id="first">H</p><p id="last">H</p></span>
        <span class="cell"><p id="neighbor">H</p></span>
        </span></span><span id="after">H</span></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "H");
    let (_, first) = rect(&reader, "first", "H");
    let (_, last) = rect(&reader, "last", "H");
    let (_, neighbor) = rect(&reader, "neighbor", "H");
    let (_, after) = rect(&reader, "after", "H");
    let pixels = reader.capture(0).unwrap();
    let first_baseline = ink_bottom(&pixels, first, 1264, 1606);
    let baseline = ink_bottom(&pixels, last, 1264, 1606);
    assert!(
        first_baseline < baseline,
        "separate cell blocks remain separate lines"
    );
    assert_ink_baseline(&pixels, &neighbor, baseline, "neighbor");
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
}

#[test]
fn native_multi_row_inline_table_uses_the_last_row_baseline() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        </style></head><body><p><span id="before">Before</span>
        <table class="inline"><tr><td id="first">Pier</td><td>Buoy</td></tr>
        <tr><td id="third">Harbor</td><td id="fourth">Light</td></tr></table>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "Before");
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, third) = rect(&reader, "third", "Harbor");
    let (_, after) = rect(&reader, "after", "After");
    assert!(first.y < third.y, "the second row follows the first row");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, third, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
}

#[test]
fn css_multi_row_inline_table_uses_the_last_row_baseline() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><p><span id="before">g</span>
        <div class="grid"><div class="row"><div class="cell" id="first">g</div>
        <div class="cell">g</div></div><div class="row"><div class="cell" id="third">g</div>
        <div class="cell" id="fourth">g</div></div></div>
        <span id="after">g</span></p></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "g");
    let (_, first) = rect(&reader, "first", "g");
    let (_, third) = rect(&reader, "third", "g");
    let (_, after) = rect(&reader, "after", "g");
    assert!(
        first.y < third.y,
        "the second CSS row follows the first row"
    );
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, third, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
}

#[test]
fn native_inline_table_colspan_spans_tracks_and_preserves_following_content() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        </style></head><body><p><span id="before">Before</span>
        <table class="inline"><tr><td colspan="2" id="merged">Merge</td><td id="right">Right</td></tr>
        <tr><td id="lower-first">Merge</td><td id="lower-middle">Middle</td>
        <td id="lower-last">Right</td></tr></table>
        <span id="after">After</span></p></body></html>"#;
    let reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "Before");
    let (_, merged) = rect(&reader, "merged", "Merge");
    let (_, lower_first) = rect(&reader, "lower-first", "Merge");
    let (_, lower_middle) = rect(&reader, "lower-middle", "Middle");
    let (_, right) = rect(&reader, "right", "Right");
    let (_, lower_last) = rect(&reader, "lower-last", "Right");
    let (_, after) = rect(&reader, "after", "After");
    assert_eq!(merged.x, lower_first.x, "colspan begins at its first track");
    assert!(lower_first.x < lower_middle.x && lower_middle.x < lower_last.x);
    assert_eq!(
        right.x, lower_last.x,
        "the next cell begins after both spanned tracks"
    );
    assert!(before.x < merged.x && lower_last.x < after.x);
}

#[test]
fn native_inline_table_coflow_uses_explicit_column_tracks() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        </style></head><body>
        <table class="inline"><col width="20%"/><col width="80%"/>
        <tr><td id="first">Pier</td><td id="second">Buoy</td></tr></table>
        </body></html>"#;
    let reader = specimen(viewport(), Some(html));
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, second) = rect(&reader, "second", "Buoy");
    assert_eq!(first.y, second.y);
    assert!(
        (210..260).contains(&(second.x - first.x)),
        "native inline-table should keep its declared 20% first track, got {} px",
        second.x - first.x
    );
}

#[test]
fn css_inline_table_colspan_spans_tracks_and_preserves_following_content() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><p><span id="before">Before</span>
        <div class="grid"><div class="row"><div class="cell" colspan="2" id="merged">Merge</div>
        <div class="cell" id="right">Right</div></div><div class="row">
        <div class="cell" id="lower-first">Merge</div><div class="cell" id="lower-middle">Middle</div>
        <div class="cell" id="lower-last">Right</div></div></div>
        <span id="after">After</span></p></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "Before");
    let (_, merged) = rect(&reader, "merged", "Merge");
    let (_, lower_first) = rect(&reader, "lower-first", "Merge");
    let (_, lower_middle) = rect(&reader, "lower-middle", "Middle");
    let (_, right) = rect(&reader, "right", "Right");
    let (_, lower_last) = rect(&reader, "lower-last", "Right");
    let (_, after) = rect(&reader, "after", "After");
    assert_eq!(merged.x, lower_first.x, "colspan begins at its first track");
    assert!(lower_first.x < lower_middle.x && lower_middle.x < lower_last.x);
    assert_eq!(
        right.x, lower_last.x,
        "the next cell begins after both spanned tracks"
    );
    assert!(before.x < merged.x && lower_last.x < after.x);
}

#[test]
fn css_inline_table_coflow_uses_explicit_column_tracks() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .columns { display:table-column-group }
        .narrow { display:table-column; width:20% }
        .wide { display:table-column; width:80% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><div class="columns"><div class="narrow"></div>
        <div class="wide"></div></div><div class="row">
        <div class="cell" id="first">Pier</div><div class="cell" id="second">Buoy</div>
        </div></div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, second) = rect(&reader, "second", "Buoy");
    assert_eq!(first.y, second.y);
    assert!(
        (210..260).contains(&(second.x - first.x)),
        "CSS inline-table should keep its declared 20% first track, got {} px",
        second.x - first.x
    );
}

#[test]
fn native_one_cell_inline_table_shares_its_host_line() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        </style></head><body><p><span id="before">Before</span>
        <table class="inline"><tr><td id="cell">Grid</td></tr></table>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "Before");
    let (_, cell) = rect(&reader, "cell", "Grid");
    let (_, after) = rect(&reader, "after", "After");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, cell, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
    assert!(before.x < cell.x && cell.x < after.x);
}

#[test]
fn css_one_cell_inline_table_shares_its_host_line() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><p><span id="before">Before</span>
        <div class="grid"><div class="row"><div class="cell" id="cell">Grid</div></div></div>
        <span id="after">After</span></p></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "Before");
    let (_, cell) = rect(&reader, "cell", "Grid");
    let (_, after) = rect(&reader, "after", "After");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, cell, 1264, 1606);
    assert_ink_baseline(&pixels, &before, baseline, "before");
    assert_ink_baseline(&pixels, &after, baseline, "after");
    assert!(before.x < cell.x && cell.x < after.x);
}

#[test]
fn css_inline_table_keeps_seventeen_columns_in_the_surrounding_paragraph() {
    let cells = (0..17)
        .map(|index| format!("<span class=\"cell\" id=\"cell-{index}\">C{index} </span>"))
        .collect::<String>();
    let html = format!(
        "<html><head><style>.grid{{display:inline-table;border-collapse:collapse}}.row{{display:table-row}}.cell{{display:table-cell;width:80px}}</style></head><body><span id=\"before\">g </span><span class=\"grid\"><span class=\"row\">{cells}</span></span><span id=\"after\">g</span></body></html>"
    );
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(&html),
    );
    let (_, before) = rect(&reader, "before", "g");
    let (_, after) = rect(&reader, "after", "g");
    let pixels = reader.capture(0).unwrap();
    let mut baseline = None;
    let mut last_cell_y = 0;
    let mut previous_x = None;
    for index in 0..17 {
        let (_, cell) = rect(&reader, &format!("cell-{index}"), &format!("C{index}"));
        let cell_baseline = ink_bottom(&pixels, cell.clone(), 1264, 1606);
        if let Some(baseline) = baseline {
            assert!(
                cell_baseline.abs_diff(baseline) <= 1,
                "column {index} escaped CSS inline co-flow"
            );
        } else {
            baseline = Some(cell_baseline);
        }
        if let Some(previous_x) = previous_x {
            assert!(cell.x > previous_x, "column {index} is out of visual order");
        }
        assert!(
            cell.y > before.y,
            "the full-width inline table follows preceding text: before y={}, cell y={}",
            before.y,
            cell.y
        );
        previous_x = Some(cell.x);
        last_cell_y = cell.y;
    }
    assert!(
        after.y > last_cell_y,
        "text follows the wrapped full-width table: table cell y={last_cell_y}, after y={}",
        after.y
    );
}

#[test]
fn css_inline_table_keeps_seventeen_rows_in_the_surrounding_paragraph() {
    let rows = (0..17)
        .map(|index| {
            format!("<div class=\"row\"><div class=\"cell\" id=\"row-{index}\">g</div></div>")
        })
        .collect::<String>();
    let html = format!(
        "<html><head><style>.grid{{display:inline-table;border-collapse:collapse}}.row{{display:table-row}}.cell{{display:table-cell}}</style></head><body><p><span id=\"before\">g</span><div class=\"grid\">{rows}</div><span id=\"after\">g</span></p></body></html>"
    );
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(&html),
    );
    let (_, before) = rect(&reader, "before", "g");
    let (_, after) = rect(&reader, "after", "g");
    let pixels = reader.capture(0).unwrap();
    let baseline = ink_bottom(&pixels, before, 1264, 1606);
    assert_ink_baseline(&pixels, &after, baseline, "after");
    let mut previous_y = None;
    for index in 0..17 {
        let (_, row) = rect(&reader, &format!("row-{index}"), "g");
        let row_baseline = ink_bottom(&pixels, row, 1264, 1606);
        if let Some(previous_y) = previous_y {
            assert!(
                row_baseline > previous_y,
                "CSS row {index} did not advance vertically"
            );
        }
        previous_y = Some(row_baseline);
    }
    assert!(previous_y.is_some_and(|value| value.abs_diff(baseline) <= 1));
}

#[test]
fn native_inline_table_preserves_empty_cell_track() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        </style></head><body><p>
        <table class="inline"><tr><td id="left">Left</td><td></td><td id="right">Right</td></tr>
        <tr><td id="lower-left">Below</td><td id="middle">Middle</td><td id="lower-right">Right</td></tr></table>
        </p></body></html>"#;
    let reader = specimen(viewport(), Some(html));
    let (_, left) = rect(&reader, "left", "Left");
    let (_, right) = rect(&reader, "right", "Right");
    let (_, lower_left) = rect(&reader, "lower-left", "Below");
    let (_, middle) = rect(&reader, "middle", "Middle");
    let (_, lower_right) = rect(&reader, "lower-right", "Right");

    assert_eq!(left.x, lower_left.x, "the first column keeps its track");
    assert_eq!(
        right.x, lower_right.x,
        "the empty second cell keeps its track"
    );
    assert!(lower_left.x < middle.x && middle.x < lower_right.x);
    assert!(left.y < lower_left.y, "the second row follows the first");
}

#[test]
fn css_inline_table_preserves_empty_cell_track() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><p>
        <div class="grid"><div class="row"><div class="cell" id="left">Left</div>
        <div class="cell"></div><div class="cell" id="right">Right</div></div>
        <div class="row"><div class="cell" id="lower-left">Below</div>
        <div class="cell" id="middle">Middle</div><div class="cell" id="lower-right">Right</div></div></div>
        </p></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, left) = rect(&reader, "left", "Left");
    let (_, right) = rect(&reader, "right", "Right");
    let (_, lower_left) = rect(&reader, "lower-left", "Below");
    let (_, middle) = rect(&reader, "middle", "Middle");
    let (_, lower_right) = rect(&reader, "lower-right", "Right");

    assert_eq!(left.x, lower_left.x, "the first column keeps its track");
    assert_eq!(
        right.x, lower_right.x,
        "the empty second cell keeps its track"
    );
    assert!(lower_left.x < middle.x && middle.x < lower_right.x);
    assert!(
        left.y < lower_left.y,
        "the second CSS row follows the first"
    );
}

#[test]
fn native_inline_table_keeps_uncovered_sparse_tracks() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        td { width:150px; vertical-align:baseline }
        </style></head><body>
        <table class="inline"><tr><td id="left">g</td><td id="middle">g</td>
        <td id="right">g</td></tr><tr><td id="lower">g</td></tr></table>
        <span id="after">g</span></body></html>"#;
    let mut reader = specimen(viewport(), Some(html));
    let (_, left) = rect(&reader, "left", "g");
    let (_, middle) = rect(&reader, "middle", "g");
    let (_, right) = rect(&reader, "right", "g");
    let (_, lower) = rect(&reader, "lower", "g");
    let (_, after) = rect(&reader, "after", "g");

    assert!(left.x < middle.x && middle.x < right.x);
    assert_eq!(left.x, lower.x, "the short row begins at the first track");
    assert!(
        after.x > right.x,
        "uncovered columns still contribute table width: left={} middle={} right={} after={}",
        left.x,
        middle.x,
        right.x,
        after.x
    );
    let pixels = reader.capture(0).unwrap();
    // Inline table baseline follows the last row, so the following text aligns
    // with the lower cell rather than the first row.
    let baseline = ink_bottom(&pixels, lower, 1264, 1606);
    // Different subpixel x positions rasterize the same final-row baseline by
    // up to two ink pixels on this grayscale capture.
    assert_ink_baseline_with_tolerance(&pixels, &after, baseline, "following text", 2);
}

#[test]
fn css_inline_table_keeps_uncovered_sparse_tracks() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell; width:150px; vertical-align:baseline }
        </style></head><body>
        <span class="grid"><span class="row"><span class="cell" id="left">g </span>
        <span class="cell" id="middle">g </span><span class="cell" id="right">g </span></span>
        <span class="row"><span class="cell" id="lower">g </span></span></span>
        <span id="after">g</span></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, left) = rect(&reader, "left", "g");
    let (_, middle) = rect(&reader, "middle", "g");
    let (_, right) = rect(&reader, "right", "g");
    let (_, lower) = rect(&reader, "lower", "g");
    let (_, after) = rect(&reader, "after", "g");

    assert!(left.x < middle.x && middle.x < right.x);
    assert_eq!(
        left.x, lower.x,
        "the short CSS row begins at the first track"
    );
    assert!(
        after.x > right.x,
        "uncovered CSS columns still contribute table width: left={} middle={} right={} after={}",
        left.x,
        middle.x,
        right.x,
        after.x
    );
    assert_eq!(
        left.y, after.y,
        "following text shares the inline-table baseline"
    );
}

#[test]
fn native_inline_table_rowspan_reserves_tracks_and_maps_each_row() {
    let html = r#"
        <html><head><style type="text/css">
        table.inline { display:inline-table; border-collapse:collapse }
        td { vertical-align:baseline }
        </style></head><body><p><span id="before">g</span>
        <table class="inline"><tr><td rowspan="2" id="merged">g</td>
        <td id="upper">g</td></tr><tr><td id="lower">g</td></tr></table>
        <span id="after">g</span></p></body></html>"#;
    let reader = specimen(viewport(), Some(html));
    let (_, before) = rect(&reader, "before", "g");
    let (_, merged) = rect(&reader, "merged", "g");
    let (_, upper) = rect(&reader, "upper", "g");
    let (_, lower) = rect(&reader, "lower", "g");
    let (_, after) = rect(&reader, "after", "g");
    assert!(upper.y < lower.y, "the lower row follows the first row");
    assert_eq!(
        merged.y, upper.y,
        "the row-spanning baseline anchors at its first row: merged={} upper={} lower={}",
        merged.y, upper.y, lower.y
    );
    assert_eq!(
        upper.x, lower.x,
        "the second column stays aligned across rows"
    );
    assert!(before.x < merged.x && merged.x < upper.x && lower.x < after.x);
}

#[test]
fn css_inline_table_rowspan_reserves_tracks_and_maps_each_row() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row } .cell { display:table-cell; vertical-align:baseline }
        </style></head><body><p><span id="before">g</span>
        <div class="grid"><div class="row"><div class="cell" rowspan="2" id="merged">g</div>
        <div class="cell" id="upper">g</div></div><div class="row">
        <div class="cell" id="lower">g</div></div></div>
        <span id="after">g</span></p></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, before) = rect(&reader, "before", "g");
    let (_, merged) = rect(&reader, "merged", "g");
    let (_, upper) = rect(&reader, "upper", "g");
    let (_, lower) = rect(&reader, "lower", "g");
    let (_, after) = rect(&reader, "after", "g");
    assert!(upper.y < lower.y, "the lower CSS row follows the first row");
    assert_eq!(
        merged.y, upper.y,
        "the row-spanning baseline anchors at its first row: merged={} upper={} lower={}",
        merged.y, upper.y, lower.y
    );
    assert_eq!(
        upper.x, lower.x,
        "the second column stays aligned across rows"
    );
    assert!(before.x < merged.x && merged.x < upper.x && lower.x < after.x);
}

#[test]
fn repair_css_tables_leaves_native_grids_and_unsupported_boxes_readable() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .cell { display:table-cell }
        </style></head><body>
        <table><tr><td id="port">Port</td><td id="shoal">Shoal</td></tr></table>
        <div class="grid"><div class="cell" id="outer">Outer</div>
        <div class="cell"><div class="grid"><div class="cell" id="nested">Nested</div>
        <div class="cell" id="channel">Channel</div></div></div></div>
        <p id="end">End</p></body></html>"#;
    let mut ordinary = specimen(viewport(), Some(html));
    let mut repaired = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    assert_eq!(ordinary.capture(0).unwrap(), repaired.capture(0).unwrap());
    for (id, word) in [
        ("port", "Port"),
        ("shoal", "Shoal"),
        ("outer", "Outer"),
        ("nested", "Nested"),
        ("channel", "Channel"),
        ("end", "End"),
    ] {
        assert_eq!(ordinary.fragment(id), repaired.fragment(id));
        rect(&repaired, id, word);
    }

    let settings = Settings {
        publisher_styles: false,
        ..viewport()
    };
    let mut disabled = specimen(settings, None);
    let mut without_author_css = specimen(
        Settings {
            repair_css_tables: true,
            ..settings
        },
        None,
    );
    assert_eq!(
        disabled.capture(0).unwrap(),
        without_author_css.capture(0).unwrap()
    );
}

#[test]
fn css_table_caption_and_column_roles_do_not_discard_a_supported_cell_grid() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .caption { display:table-caption }
        .columns { display:table-column-group } .column { display:table-column }
        .narrow { width:20% } .wide { width:60% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><div class="caption" id="heading">Harbor data</div>
        <div class="columns"><col class="column narrow" span="2"/><col class="column wide"/></div>
        <div class="row"><div class="cell" id="first">Pier</div><div class="cell" id="second">Buoy</div>
        <div class="cell" id="third">Tern</div></div>
        </div></body></html>"#;
    let mut reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    assert_eq!(reader.page_count(), 1);
    assert_eq!(reader.matches("Harbor data").len(), 1);
    let (_, first) = rect(&reader, "first", "Pier");
    let (_, second) = rect(&reader, "second", "Buoy");
    let (_, third) = rect(&reader, "third", "Tern");
    assert_eq!(first.y, second.y);
    assert_eq!(second.y, third.y);
    assert!(first.x < second.x && second.x < third.x);
    assert!(
        (210..260).contains(&(second.x - first.x)),
        "declared 20% first column starts the second cell at {} px",
        second.x - first.x
    );
    assert!(
        (210..260).contains(&(third.x - second.x)),
        "col span=2 repeats its width for the second track: {} px",
        third.x - second.x
    );
}

#[test]
fn childless_css_column_group_span_shares_its_total_width_hint() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .columns { display:table-column-group; width:20% }
        .wide { display:table-column; width:80% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><colgroup class="columns" span="2"></colgroup><col class="wide"/>
        <div class="row"><div class="cell" id="one">Pier</div>
        <div class="cell" id="two">Buoy</div><div class="cell" id="three">Tern</div></div>
        </div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, first) = rect(&reader, "one", "Pier");
    let (_, second) = rect(&reader, "two", "Buoy");
    let (_, third) = rect(&reader, "three", "Tern");
    assert_eq!(first.y, second.y);
    assert_eq!(second.y, third.y);
    assert!(
        (95..150).contains(&(second.x - first.x)) && (95..150).contains(&(third.x - second.x)),
        "a childless 20% column group should share its width across two tracks: {}, {}",
        second.x - first.x,
        third.x - second.x
    );
}

#[test]
fn css_column_group_total_width_is_shared_across_child_columns() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .columns { display:table-column-group; width:20% }
        .column { display:table-column } .wide { display:table-column; width:80% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><colgroup class="columns"><col class="column" style="width:auto"/>
        <col class="column"/></colgroup>
        <col class="wide"/><div class="row"><div class="cell" id="one">Pier</div>
        <div class="cell" id="two">Buoy</div><div class="cell" id="three">Tern</div></div>
        </div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, first) = rect(&reader, "one", "Pier");
    let (_, second) = rect(&reader, "two", "Buoy");
    let (_, third) = rect(&reader, "three", "Tern");
    assert_eq!(first.y, second.y);
    assert_eq!(second.y, third.y);
    assert!(
        (95..150).contains(&(second.x - first.x)) && (95..150).contains(&(third.x - second.x)),
        "a 20% group width should be divided across its two child tracks: {}, {}",
        second.x - first.x,
        third.x - second.x
    );
}

#[test]
fn css_column_group_width_still_applies_when_a_child_has_its_own_width() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .columns { display:table-column-group; width:20% }
        .column { display:table-column } .narrow { width:5% }
        .wide { display:table-column; width:80% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><colgroup class="columns"><col class="column narrow"/>
        <col class="column"/></colgroup><col class="wide"/>
        <div class="row"><div class="cell" id="one">Pier</div>
        <div class="cell" id="two">Buoy</div><div class="cell" id="three">Tern</div></div>
        </div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, first) = rect(&reader, "one", "Pier");
    let (_, second) = rect(&reader, "two", "Buoy");
    let (_, third) = rect(&reader, "three", "Tern");
    assert_eq!(first.y, second.y);
    assert_eq!(second.y, third.y);
    assert!(
        (220..285).contains(&(third.x - first.x)),
        "group width should total about 20% after counting the 5% child: {}",
        third.x - first.x
    );
}

#[test]
fn css_percentage_column_group_counts_fixed_child_widths() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .columns { display:table-column-group; width:20% }
        .column { display:table-column } .fixed { width:80px }
        .wide { display:table-column; width:80% }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body>
        <div class="grid"><colgroup class="columns"><col class="column fixed"/>
        <col class="column"/></colgroup><col class="wide"/>
        <div class="row"><div class="cell" id="one">Pier</div>
        <div class="cell" id="two">Buoy</div><div class="cell" id="three">Tern</div></div>
        </div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, first) = rect(&reader, "one", "Pier");
    let (_, second) = rect(&reader, "two", "Buoy");
    let (_, third) = rect(&reader, "three", "Tern");
    assert_eq!(first.y, second.y);
    assert_eq!(second.y, third.y);
    assert!(
        (220..285).contains(&(third.x - first.x)),
        "fixed child width should count toward the 20% group total: {}",
        third.x - first.x
    );
}

#[test]
fn css_table_cells_honor_bounded_rowspan_and_colspan_placement() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .row { display:table-row } .cell { display:table-cell }
        </style></head><body><div class="grid">
        <div class="row"><div class="cell" id="merged" colspan="2" rowspan="2">Across the harbor inlet</div>
        <div class="cell" id="north">North berth</div></div>
        <div class="row"><div class="cell" id="south">South berth</div></div>
        <div class="row"><div class="cell" id="east">East pier</div>
        <div class="cell" id="center">Center dock</div><div class="cell" id="west">West pier</div></div>
        </div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, north) = rect(&reader, "north", "North");
    let (_, south) = rect(&reader, "south", "South");
    let (_, east) = rect(&reader, "east", "East");
    let (_, center) = rect(&reader, "center", "Center");
    let (_, west) = rect(&reader, "west", "West");
    assert!(north.y < south.y);
    assert_eq!(north.x, south.x, "rowspan reserves both occupied columns");
    assert!(east.x < center.x && center.x < west.x);
    assert_eq!(north.x, west.x, "colspan places North after two tracks");
}

#[test]
fn css_table_span_overflow_leaves_source_text_readable() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .row { display:table-row } .cell { display:table-cell }
        </style></head><body><div class="grid"><div class="row">
        <div class="cell" id="too-wide" colspan="65">Overflow remains readable</div>
        <div class="cell">Neighbor remains readable</div></div></div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    assert_eq!(reader.matches("Overflow remains readable").len(), 1);
    assert_eq!(reader.matches("Neighbor remains readable").len(), 1);
}

#[test]
fn css_table_rowspan_zero_ends_at_its_row_group() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .group { display:table-row-group }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><div class="grid"><div class="group">
        <div class="row"><div class="cell" id="held" rowspan="0">Held berth</div>
        <div class="cell" id="top">Group top</div></div>
        <div class="row"><div class="cell" id="bottom">Group bottom</div></div>
        </div><div class="row"><div class="cell" id="after-left">Next group left</div>
        <div class="cell" id="after-right">Next group right</div></div></div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, top) = rect(&reader, "top", "Group");
    let (_, bottom) = rect(&reader, "bottom", "Group");
    let (_, after_left) = rect(&reader, "after-left", "Next");
    let (_, after_right) = rect(&reader, "after-right", "Next");
    assert_eq!(top.x, bottom.x, "rowspan=0 fills its row group");
    assert!(after_left.x < after_right.x);
    assert!(
        after_left.x < top.x,
        "rowspan=0 must not cross the group boundary"
    );
}

#[test]
fn css_row_group_repairs_direct_cells_into_an_anonymous_row() {
    let html = r#"
        <html><head><style type="text/css">
        .grid { display:table } .group { display:table-row-group }
        .row { display:table-row } .cell { display:table-cell }
        </style></head><body><div class="grid"><div class="group">
        <div class="cell" id="held" rowspan="0">Held berth</div>
        <div class="cell" id="top">Group top</div>
        <div class="row"><div class="cell" id="bottom">Group bottom</div></div>
        </div><div class="row"><div class="cell" id="after-left">Next group left</div>
        <div class="cell" id="after-right">Next group right</div></div></div></body></html>"#;
    let reader = specimen(
        Settings {
            repair_css_tables: true,
            ..viewport()
        },
        Some(html),
    );
    let (_, top) = rect(&reader, "top", "Group");
    let (_, bottom) = rect(&reader, "bottom", "Group");
    let (_, after_left) = rect(&reader, "after-left", "Next");
    let (_, after_right) = rect(&reader, "after-right", "Next");
    assert!(
        top.y < bottom.y,
        "the explicit row follows the anonymous row"
    );
    assert_eq!(
        top.x, bottom.x,
        "rowspan=0 reserves its column through the group"
    );
    assert!(after_left.x < after_right.x);
    assert!(
        after_left.x < top.x,
        "rowspan=0 must not escape its row group"
    );
}

#[test]
fn css_table_preserves_direct_text_runs_around_structural_rows() {
    use crate::book_style::BookStyle;
    use crate::table_layout::TableKey;

    let markup = r#"<html><head><style>
        .grid { display:table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="grid">
        Direct start
        <div class="row">
          <div class="cell">Left cell</div><div class="cell">Right cell</div>
        </div>
        Direct end
      </div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);

    let cell_for = |text: &str| {
        let block = source
            .blocks
            .iter()
            .find(|block| block.text.contains(text))
            .unwrap_or_else(|| panic!("missing source block for {text:?}"));
        flow.block_cell(block)
            .unwrap_or_else(|| panic!("{text:?} did not enter the repaired table"))
    };
    let start = cell_for("Direct start");
    let left = cell_for("Left cell");
    let right = cell_for("Right cell");
    let end = cell_for("Direct end");
    for cell in [start, left, right, end] {
        assert_eq!(cell.table, TableKey::Css(grid));
    }
    assert!(start.anonymous && end.anonymous);
    assert_eq!((start.row, left.row, right.row, end.row), (0, 1, 1, 2));
}

#[test]
fn css_inline_table_row_maps_multiple_direct_text_runs_to_anonymous_cells() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body><p>
      <span class="grid" id="grid">
        <span class="row" id="row">Leading text
          <span class="cell" id="first-cell">Cell one</span>
          Middle text
          <span class="cell" id="second-cell">Cell two</span>
          Trailing text
        </span>
      </span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let row = element("row");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let direct_cell = |needle: &str| {
        source
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .flow_origins
                    .source_text_spans(&block.text)?
                    .into_iter()
                    .find_map(|(owner, bytes)| {
                        (owner == row && block.text.get(bytes.clone())?.contains(needle))
                            .then(|| flow.css_text_cell(block_index, owner, &bytes))
                            .flatten()
                    })
            })
            .unwrap_or_else(|| panic!("missing mapped row text {needle:?}"))
    };
    let leading = direct_cell("Leading text");
    let middle = direct_cell("Middle text");
    let trailing = direct_cell("Trailing text");
    let first = flow.cell(element("first-cell")).unwrap();
    let second = flow.cell(element("second-cell")).unwrap();

    for cell in [leading, middle, trailing, first, second] {
        assert_eq!(cell.table, crate::table_layout::TableKey::Css(grid));
        assert_eq!(cell.row, 0);
    }
    assert!(leading.anonymous && middle.anonymous && trailing.anonymous);
    assert_eq!(
        [
            leading.column,
            first.column,
            middle.column,
            second.column,
            trailing.column
        ],
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        flow.cells()
            .iter()
            .filter(|(element, cell)| *element == row && cell.anonymous)
            .count(),
        3
    );

    let mut widths = crate::table_widths::TableWidths::collect_css_with_ranges(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        crate::Settings::default(),
        |block, range, _cell| {
            let text = range.map_or(block.text.as_str(), |range| {
                block.text.get(range.start..range.end).unwrap_or_default()
            });
            let width = u32::try_from(text.len()).unwrap_or(0) * 8;
            (width, width)
        },
    );
    let tracks = widths.get_mut(&grid).expect("inline table width plan");
    tracks.resolve_css(600, false);
    let (_, track_widths) = tracks.inline_track_widths().unwrap();
    assert!(track_widths[usize::from(leading.column)] > track_widths[usize::from(first.column)]);
    assert!(track_widths[usize::from(middle.column)] > track_widths[usize::from(second.column)]);
    assert!(track_widths[usize::from(trailing.column)] > track_widths[usize::from(second.column)]);
}

#[test]
fn css_inline_table_groups_direct_text_and_eligible_block_children_in_one_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .boxed { display:block }
    </style></head><body><p>
      <span class="grid" id="grid">
        <span class="row" id="row">Leading text
          <div class="boxed" id="boxed">Block child</div>
          <span class="cell" id="cell">Cell text</span>
          Trailing text
        </span>
      </span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let explicit = element("cell");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let text_cell = |needle: &str| {
        source
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .flow_origins
                    .source_text_spans(&block.text)?
                    .into_iter()
                    .find_map(|(owner, bytes)| {
                        block
                            .text
                            .get(bytes.clone())?
                            .contains(needle)
                            .then(|| flow.css_text_cell(block_index, owner, &bytes))
                            .flatten()
                    })
            })
            .unwrap_or_else(|| panic!("missing mapped text {needle:?}"))
    };
    let leading = text_cell("Leading text");
    let child = text_cell("Block child");
    let trailing = text_cell("Trailing text");
    let explicit_cell = flow.cell(explicit).unwrap();

    assert_eq!(leading, child);
    assert_eq!(
        [leading.column, explicit_cell.column, trailing.column],
        [0, 1, 2]
    );
    assert_eq!(leading.table, crate::table_layout::TableKey::Css(grid));
    assert_eq!(trailing.table, crate::table_layout::TableKey::Css(grid));
}

#[test]
fn css_inline_table_maps_block_children_in_a_source_backed_row_run() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .boxed { display:block }
    </style></head><body>
      <div class="grid" id="grid"><div class="row" id="row">Leading text
        <div class="boxed" id="boxed">Block child</div>
        <span class="cell" id="cell">Cell text</span>
        Trailing text
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let explicit = element("cell");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let text_cell = |needle: &str| {
        source
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .flow_origins
                    .source_text_spans_with_boundaries(&block.text)?
                    .into_iter()
                    .find_map(|(source_owner, bytes)| {
                        block
                            .text
                            .get(bytes.clone())?
                            .contains(needle)
                            .then(|| flow.css_text_cell(block_index, source_owner, &bytes))
                            .flatten()
                    })
            })
            .unwrap_or_else(|| panic!("missing mapped text {needle:?}"))
    };
    let leading = text_cell("Leading text");
    let child = text_cell("Block child");
    let trailing = text_cell("Trailing text");
    let explicit_cell = flow.cell(explicit).unwrap();

    assert_eq!(leading, child);
    assert_eq!(
        [leading.column, explicit_cell.column, trailing.column],
        [0, 1, 2]
    );
    assert_eq!(leading.table, crate::table_layout::TableKey::Css(grid));
    assert_eq!(trailing.table, crate::table_layout::TableKey::Css(grid));
}

#[test]
fn css_inline_table_groups_a_sized_row_image_with_adjacent_direct_text() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="grid"><div class="row" id="row">Leading text
        <img id="image" src="../images/shore.png" width="72" height="48"/>
        Trailing text
        <span class="cell" id="cell">Cell text</span>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let image_block = source
        .blocks
        .iter()
        .find(|block| !block.images.is_empty())
        .unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let row = element("row");
    let image = element("image");
    let explicit = element("cell");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let text_cell = |needle: &str| {
        source
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .flow_origins
                    .source_text_spans_with_boundaries(&block.text)?
                    .into_iter()
                    .find_map(|(owner, bytes)| {
                        (owner == row && block.text.get(bytes.clone())?.contains(needle))
                            .then(|| flow.css_text_cell(block_index, owner, &bytes))
                            .flatten()
                    })
            })
            .unwrap_or_else(|| panic!("missing mapped text {needle:?}"))
    };
    let leading = text_cell("Leading text");
    let trailing = text_cell("Trailing text");
    let image_cell = flow
        .css_owner(image)
        .and_then(|owner| flow.cell(owner))
        .expect("the inline image belongs to the anonymous row-text cell");
    let explicit_cell = flow.cell(explicit).unwrap();

    assert_eq!(leading, image_cell);
    assert_eq!(leading, trailing);
    assert_eq!([leading.column, explicit_cell.column], [0, 1]);
    assert_eq!(leading.table, crate::table_layout::TableKey::Css(grid));

    let block_index = source
        .blocks
        .iter()
        .position(|block| std::ptr::eq(block, image_block))
        .unwrap();
    let row_text_bytes: usize = image_block
        .flow_origins
        .source_text_spans_with_boundaries(&image_block.text)
        .unwrap()
        .into_iter()
        .filter_map(|(owner, range)| {
            (owner == row && flow.css_text_cell(block_index, owner, &range) == Some(leading))
                .then_some(range.len())
        })
        .sum();
    let mut widths = crate::table_widths::TableWidths::collect_css_with_ranges(
        &source,
        &styles,
        &flow,
        40.0,
        600,
        Settings::default(),
        |block, range, _| {
            let text = range
                .as_ref()
                .and_then(|range| block.text.get((*range).clone()))
                .unwrap_or(&block.text);
            (0, u32::try_from(text.len()).unwrap_or(0) * 8)
        },
    );
    let tracks = widths.get_mut(&grid).unwrap();
    tracks.resolve_css(600, false);
    let (_, track_widths) = tracks.inline_track_widths().unwrap();
    assert!(
        track_widths[usize::from(leading.column)] >= row_text_bytes as u32 * 8 + 72,
        "text/image track omitted intrinsic image width: tracks={track_widths:?}, text_bytes={row_text_bytes}, cell={leading:?}"
    );
}

#[test]
fn css_inline_table_maps_row_owned_ruby_to_its_anonymous_text_cell() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body>
      <div class="grid" id="grid"><div class="row" id="row">Before
        <ruby id="ruby">日<rt>にち</rt></ruby>
        after <span class="cell" id="cell">Cell text</span>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let block_index = source
        .blocks
        .iter()
        .position(|block| !block.ruby.is_empty())
        .expect("the source row retains its ruby record");
    let block = &source.blocks[block_index];
    let annotation = &block.ruby[0];
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let ruby = element("ruby");
    let explicit = element("cell");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let base_cell = block
        .flow_origins
        .source_text_spans_with_boundaries(&block.text)
        .unwrap()
        .into_iter()
        .find_map(|(owner, bytes)| {
            (bytes.start <= annotation.bytes.start && annotation.bytes.end <= bytes.end)
                .then(|| flow.css_text_cell(block_index, owner, &bytes))
                .flatten()
        })
        .expect("the ruby base maps to the row's anonymous cell");
    let ruby_cell = flow
        .css_owner(annotation.element)
        .and_then(|owner| flow.cell(owner))
        .expect("the ruby annotation owner maps to its anonymous cell");
    let explicit_cell = flow.cell(explicit).unwrap();

    assert_eq!(base_cell, ruby_cell);
    assert_eq!(
        flow.css_owner(ruby).and_then(|owner| flow.cell(owner)),
        Some(base_cell)
    );
    assert_eq!([base_cell.column, explicit_cell.column], [0, 1]);
    assert_eq!(base_cell.table, crate::table_layout::TableKey::Css(grid));
}

#[test]
fn css_inline_table_preserves_an_empty_explicit_cell_between_row_text_runs() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
    </style></head><body><p>
      <span class="grid" id="grid"><span class="row" id="row">Leading text
        <span class="cell" id="empty"></span>
        Trailing text
      </span></span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let element = |id: &str| {
        source
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("missing element {id:?}"))
    };
    let grid = element("grid");
    let row = element("row");
    let empty = element("empty");
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let text_cell = |needle: &str| {
        source
            .blocks
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .flow_origins
                    .source_text_spans_with_boundaries(&block.text)?
                    .into_iter()
                    .find_map(|(owner, bytes)| {
                        (owner == row && block.text.get(bytes.clone())?.contains(needle))
                            .then(|| flow.css_text_cell(block_index, owner, &bytes))
                            .flatten()
                    })
            })
            .unwrap_or_else(|| panic!("missing mapped text {needle:?}"))
    };
    let leading = text_cell("Leading text");
    let trailing = text_cell("Trailing text");
    let empty_cell = flow
        .cell(empty)
        .expect("empty explicit cell keeps its grid slot");

    assert_eq!(
        [leading.column, empty_cell.column, trailing.column],
        [0, 1, 2]
    );
    assert_eq!(leading.table, crate::table_layout::TableKey::Css(grid));
    assert_eq!(trailing.table, crate::table_layout::TableKey::Css(grid));
}

#[test]
fn css_inline_table_falls_back_for_direct_text_with_decorated_child() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .cell { display:table-cell }
        .boxed { display:block; background:#ddd }
    </style></head><body><p>
      <span class="grid"><span class="row" id="row">Leading text
        <div class="boxed">Decorated child</div>
        <span class="cell" id="cell">Cell text</span>
      </span></span>
    </p></body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    assert!(
        !flow.has_repaired_css(),
        "a child background must not be stretched over a synthetic mixed-content cell"
    );
}

#[test]
fn css_inline_table_keeps_box_decoration_on_a_single_anonymous_block_child() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table }
        .row { display:table-row }
        .decorated { display:block; background:#ddd; border:2px solid black; padding:4px }
    </style></head><body>
      <div class="grid" id="grid"><div class="row">
        <p class="decorated" id="decorated">Styled cell content</p>
      </div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let decorated = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("decorated"))
        .unwrap();
    let grid = source
        .elements
        .iter()
        .position(|element| element.id.as_deref() == Some("grid"))
        .unwrap();

    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);
    let cell = flow
        .cell(decorated)
        .expect("block child maps to an anonymous cell");
    assert_eq!(cell.table, crate::table_layout::TableKey::Css(grid));
    assert!(cell.anonymous, "the CSS table fix-up remains synthetic");
    assert!(
        styles[decorated].borders.is_some(),
        "the child border was parsed"
    );
    assert!(
        styles[decorated]
            .padding
            .iter()
            .any(|edge| { edge.box_pixels(1, 1.0) > 0.0 }),
        "the child padding was parsed"
    );
    assert!(
        cell.styled_anonymous,
        "the child's fill and box edges reach the cell painter"
    );
}

#[test]
fn css_inline_table_falls_back_for_child_border_in_collapsed_border_grid() {
    use crate::book_style::BookStyle;

    let markup = r#"<html><head><style>
        .grid { display:inline-table; border-collapse:collapse }
        .row { display:table-row }
        .decorated { display:block; border:2px solid black; padding:4px }
    </style></head><body>
      <div class="grid"><div class="row"><p class="decorated">Styled cell content</p></div></div>
    </body></html>"#;
    let source = crate::source::Source::parse(markup).unwrap();
    let mut book = Book::open(&crate::test_fixture("field-notes-epub3.epub")).unwrap();
    let href = book.chapters[0].href.clone();
    let mut fonts =
        crate::font_context(&[crate::test_fixture("fonts/NotoSans-Regular.ttf")]).unwrap();
    let styles = BookStyle::load(&mut book, &href, &source, &mut fonts).compute(&source.elements);
    let flow =
        crate::table_layout::TableFlow::identity(&source).with_repaired_css(&source, &styles);

    assert!(
        !flow.has_repaired_css(),
        "child borders must not be merged as table-cell borders"
    );
}

#[test]
fn repair_css_tables_keep_cells_selectable_after_page_breaks() {
    // Fixed column positions below assume the table's `width: 70%` is not
    // applied; this test is about selection across page breaks.
    let settings = Settings {
        height: 315,
        repair_css_tables: true,
        block_width: crate::BlockWidthMode::Ignore,
        ..viewport()
    };
    let mut repaired = specimen(settings, None);
    assert!(repaired.page_count() >= 3);
    let (_, first) = rect(&repaired, "pier", "Pier");
    for (a, b) in [
        ("Pier", "Buoy"),
        ("North", "South"),
        ("Light", "Dark"),
        ("Sand", "Rock"),
        ("Rope", "Mast"),
    ] {
        pair(&repaired, a, b, 642);
    }
    let (last, _) = rect(&repaired, "mast", "Mast");
    assert!(last > 0);
    assert!(first.x >= settings.margin as i32);
    for page in 0..repaired.page_count() {
        assert_eq!(
            repaired.capture(page).unwrap().len(),
            (settings.width * settings.height) as usize
        );
    }
}
