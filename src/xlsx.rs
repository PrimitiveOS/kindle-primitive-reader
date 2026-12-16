//! Bounded, read-only SpreadsheetML import for Reader.
//!
//! The workbook's sheet order and shared-string table define the reading order.
//! Formula cells show their stored result when available; Reader never evaluates
//! formulas, external workbooks, macros, or embedded objects.

use crate::Result;
use crate::epub::{Destination, TocEntry, check_zip_directory, is_archive_path};
use crate::loose::{CHAPTER_PATH, Document};
use roxmltree::{Document as Xml, Node, ParsingOptions};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Seek};
use zip::{CompressionMethod, ZipArchive};

pub(crate) const MAX_INPUT: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 1024;
const MAX_PART_BYTES: usize = 4 * 1024 * 1024;
const MAX_SHARED_STRINGS_BYTES: usize = 8 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_SHEETS: usize = 256;
const MAX_CELLS: usize = 200_000;
const MAX_ROWS: usize = 100_000;
const MAX_CELL_STYLES: usize = 16_384;
const MAX_NUMBER_FORMATS: usize = 1_024;
const MAX_MERGED_RANGES: usize = 1_024;
const MAX_DRAWINGS_PER_SHEET: usize = 64;
const MAX_DRAWING_ANCHORS: usize = 2_048;
const MAX_IMAGES: usize = 128;
const MAX_CHARTS: usize = 128;
const MAX_CHART_SERIES: usize = 32;
const MAX_CHART_POINTS: usize = 512;
const MAX_CHART_POINTS_PER_WORKBOOK: usize = 8_192;
const MAX_CHART_LABEL_CHARS: usize = 256;
const MAX_CHART_FORMAT_CODE_BYTES: usize = 255;
const MAX_DRAWING_TEXT_CHARS: usize = 2_048;
const MAX_SMARTART_DIAGRAMS: usize = 128;
const MAX_SMARTART_POINTS: usize = 128;
const MAX_SMARTART_TEXT_CHARS: usize = 512;
const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_TOTAL_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_DESCRIPTION_CHARS: usize = 1_024;
const MAX_XML_NODES: u32 = 300_000;
const MAX_PATH_BYTES: usize = 512;
const MAX_CELL_TEXT_BYTES: usize = 64 * 1024;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const STRICT_MAIN_NS: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_OFFICE_REL: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const STRICT_DRAWING_NS: &str = "http://purl.oclc.org/ooxml/drawingml/main";
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const STRICT_CHART_NS: &str = "http://purl.oclc.org/ooxml/drawingml/chart";
const SHEET_DRAWING_NS: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const STRICT_SHEET_DRAWING_NS: &str = "http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing";
const DIAGRAM_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const STRICT_DIAGRAM_NS: &str = "http://purl.oclc.org/ooxml/drawingml/diagram";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const CORE_NS: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const DCTERMS_NS: &str = "http://purl.org/dc/terms/";
const MAIN_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";

#[derive(Clone)]
struct Sheet {
    name: String,
    path: String,
    hidden: bool,
}

#[derive(Clone, Copy, Default)]
struct CellFormat {
    numeric: NumericFormat,
}

#[derive(Clone, Copy, Default)]
enum NumericFormat {
    #[default]
    General,
    Fixed {
        decimals: usize,
        grouping: bool,
        negative_parentheses: bool,
    },
    Percent {
        decimals: usize,
        negative_parentheses: bool,
    },
    Date,
    DateTime {
        seconds: bool,
        am_pm: bool,
    },
    Time {
        seconds: bool,
        elapsed: bool,
        am_pm: bool,
    },
    MinuteSecond,
    Text,
}

#[derive(Default)]
struct CellFormats {
    formats: Vec<CellFormat>,
    custom: HashMap<u32, NumericFormat>,
}

impl CellFormats {
    fn get(&self, index: usize) -> Option<CellFormat> {
        self.formats.get(index).copied()
    }
}

#[derive(Clone)]
enum CellLink {
    External(String),
    Internal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorksheetImage {
    column: usize,
    path: String,
    alt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorksheetDrawingText {
    column: usize,
    text: String,
    hierarchy_depth: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorksheetChart {
    title: String,
    kind: String,
    series: Vec<ChartSeries>,
    truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChartSeries {
    name: String,
    points: Vec<(String, String)>,
}

pub(crate) fn open(mut input: impl Read + Seek, len: u64, fallback: &str) -> Result<Document> {
    if len > MAX_INPUT as u64 {
        return Err("The spreadsheet exceeds the 32 MiB input limit".into());
    }
    let count = check_zip_directory(&mut input, len)
        .map_err(|_| "The spreadsheet has an invalid ZIP directory")?;
    if count > MAX_ENTRIES {
        return Err("The spreadsheet contains too many package entries".into());
    }

    let mut zip = ZipArchive::new(input)?;
    if zip.len() != count {
        return Err("The spreadsheet contains ambiguous or duplicate ZIP entries".into());
    }
    let mut parts = HashMap::with_capacity(count);
    let mut expanded = 0_u64;
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index)?;
        let name = std::str::from_utf8(entry.name_raw())?.trim_end_matches('/');
        if name.len() > MAX_PATH_BYTES
            || !is_archive_path(name)
            || entry.encrypted()
            || entry.is_symlink()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err("The spreadsheet contains an unsafe or unsupported package entry".into());
        }
        if !entry.is_dir() {
            expanded = expanded
                .checked_add(entry.size())
                .ok_or("The spreadsheet package size overflows")?;
            if expanded > MAX_EXPANDED_BYTES {
                return Err("The spreadsheet expands beyond the 64 MiB limit".into());
            }
            if parts.insert(name.to_owned(), index).is_some() {
                return Err("The spreadsheet contains duplicate package paths".into());
            }
        }
    }

    let types = read_xml_part(&mut zip, &parts, "[Content_Types].xml", MAX_PART_BYTES)?;
    let content_types = content_types(&types)?;
    let root_rels = read_xml_part(&mut zip, &parts, "_rels/.rels", MAX_PART_BYTES)?;
    let root_rels = relationships(&root_rels, "")?;
    let mut workbook_targets = root_rels
        .values()
        .filter(|relation| relation.kind.ends_with("/officeDocument") && !relation.external)
        .map(|relation| relation.target.clone());
    let workbook_path = workbook_targets
        .next()
        .ok_or("The spreadsheet has no workbook relationship")?;
    if workbook_targets.next().is_some() {
        return Err("The spreadsheet contains multiple workbook relationships".into());
    }
    if content_types.get(&workbook_path).map(String::as_str) != Some(MAIN_CONTENT_TYPE) {
        return Err("The package does not declare a macro-free SpreadsheetML workbook".into());
    }

    let workbook_xml = read_xml_part(&mut zip, &parts, &workbook_path, MAX_PART_BYTES)?;
    let workbook = parse_xml(&workbook_xml)?;
    let root = workbook.root_element();
    if !is_main_node(root, "workbook") {
        return Err("The spreadsheet workbook has an unsupported XML namespace".into());
    }
    let date_1904 = root
        .children()
        .find(|node| is_main_node(*node, "workbookPr"))
        .and_then(|node| node.attribute("date1904"))
        .map(parse_ooxml_bool)
        .transpose()?
        .unwrap_or(false);
    let rels_path = relationships_name(&workbook_path);
    let workbook_rels_xml = read_xml_part(&mut zip, &parts, &rels_path, MAX_PART_BYTES)?;
    let workbook_rels = relationships(&workbook_rels_xml, &workbook_path)?;
    let style_relations: Vec<_> = workbook_rels
        .values()
        .filter(|relation| relation.kind.ends_with("/styles") && !relation.external)
        .collect();
    if style_relations.len() > 1 {
        return Err("The spreadsheet contains multiple styles relationships".into());
    }
    let cell_formats = style_relations
        .first()
        .map(|relation| read_xml_part(&mut zip, &parts, &relation.target, MAX_PART_BYTES))
        .transpose()?
        .map(|xml| parse_cell_formats(&xml))
        .transpose()?
        .unwrap_or_default();
    let mut sheets = Vec::new();
    let mut sheet_names = HashSet::new();
    let mut sheet_paths = HashSet::new();
    let sheets_node = root
        .children()
        .find(|node| is_main_node(*node, "sheets"))
        .ok_or("The spreadsheet workbook has no sheet list")?;
    for node in sheets_node
        .children()
        .filter(|node| is_main_node(*node, "sheet"))
    {
        let name = clean_label(node.attribute("name").unwrap_or("Sheet"), 160);
        if name.is_empty() || !sheet_names.insert(name.to_lowercase()) {
            return Err("The spreadsheet has an empty or duplicate worksheet name".into());
        }
        let id = node
            .attribute((OFFICE_REL, "id"))
            .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
            .ok_or("A worksheet has no package relationship")?;
        let relation = workbook_rels
            .get(id)
            .filter(|relation| relation.kind.ends_with("/worksheet") && !relation.external)
            .ok_or("A worksheet relationship is missing or unsupported")?;
        if !sheet_paths.insert(relation.target.clone()) {
            return Err("The spreadsheet links multiple sheet names to one worksheet part".into());
        }
        sheets.push(Sheet {
            name,
            path: relation.target.clone(),
            hidden: node
                .attribute("state")
                .is_some_and(|state| state != "visible"),
        });
        if sheets.len() > MAX_SHEETS {
            return Err("The spreadsheet contains too many worksheets".into());
        }
    }
    if sheets.is_empty() {
        return Err("The spreadsheet contains no worksheets".into());
    }

    let shared_strings = workbook_rels
        .values()
        .find(|relation| relation.kind.ends_with("/sharedStrings") && !relation.external)
        .map(|relation| read_xml_part(&mut zip, &parts, &relation.target, MAX_SHARED_STRINGS_BYTES))
        .transpose()?
        .map(|xml| parse_shared_strings(&xml))
        .transpose()?
        .unwrap_or_default();
    let (title, author, description, keywords, language) =
        core_properties(&mut zip, &parts, &root_rels)?;
    let title = title
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_owned());

    let sheet_ids: HashMap<_, _> = sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| (sheet.name.to_lowercase(), index))
        .collect();
    let mut output = String::from(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta charset=\"utf-8\"/><title>",
    );
    escape_into(&mut output, &title);
    output.push_str("</title>");
    if let Some(author) = &author {
        output.push_str("<meta name=\"author\" content=\"");
        escape_into(&mut output, author);
        output.push_str("\"/>");
    }
    if let Some(description) = &description {
        output.push_str("<meta name=\"description\" content=\"");
        escape_into(&mut output, description);
        output.push_str("\"/>");
    }
    if let Some(keywords) = &keywords {
        output.push_str("<meta name=\"keywords\" content=\"");
        escape_into(&mut output, keywords);
        output.push_str("\"/>");
    }
    output.push_str("</head><body>");
    let mut toc = Vec::with_capacity(sheets.len());
    let mut total_cells = 0_usize;
    let mut total_rows = 0_usize;
    let mut images = BTreeMap::new();
    let mut image_paths = HashMap::new();
    let mut image_bytes = 0_usize;
    let mut drawing_anchor_count = 0_usize;
    let mut chart_count = 0_usize;
    let mut chart_point_count = 0_usize;
    let mut smartart_count = 0_usize;
    for (sheet_index, sheet) in sheets.iter().enumerate() {
        let fragment = format!("sheet-{sheet_index}");
        toc.push(TocEntry {
            label: if sheet.hidden {
                format!("{} (hidden)", sheet.name)
            } else {
                sheet.name.clone()
            },
            depth: 0,
            destination: Some(Destination {
                path: CHAPTER_PATH.to_owned(),
                fragment: Some(fragment.clone()),
            }),
        });
        push_bounded(&mut output, &format!("<section id=\"{fragment}\"><h1>"))?;
        escape_into(&mut output, &sheet.name);
        if sheet.hidden {
            output.push_str(" (hidden)");
        }
        output.push_str("</h1>");
        let worksheet_xml = read_xml_part(&mut zip, &parts, &sheet.path, MAX_PART_BYTES)?;
        let worksheet = parse_xml(&worksheet_xml)?;
        if !is_main_node(worksheet.root_element(), "worksheet") {
            return Err("A worksheet has an unsupported XML namespace".into());
        }
        let links = sheet_links(
            &mut zip,
            &parts,
            &sheet.path,
            &worksheet,
            sheet_index,
            &sheet_ids,
        )?;
        let (mut illustrations, mut chart_illustrations, mut drawing_texts) = sheet_illustrations(
            &mut zip,
            &parts,
            &sheet.path,
            &worksheet,
            date_1904,
            &mut image_paths,
            &mut images,
            &mut image_bytes,
            &mut drawing_anchor_count,
            &mut chart_count,
            &mut chart_point_count,
            &mut smartart_count,
        )?;
        let merged = merged_ranges(&worksheet)?;
        let mut rendered_rows = 0;
        output.push_str("<table><tbody>");
        let mut implicit_row = 0_usize;
        for row in worksheet
            .descendants()
            .filter(|node| is_main_node(*node, "row"))
        {
            let next_row = implicit_row.saturating_add(1);
            let row_number = row
                .attribute("r")
                .and_then(|number| number.parse::<usize>().ok())
                .filter(|number| (1..=1_048_576).contains(number))
                .unwrap_or(next_row);
            implicit_row = row_number;
            let mut earlier_rows: BTreeSet<_> = illustrations
                .range(..row_number)
                .map(|(image_row, _)| *image_row)
                .collect();
            earlier_rows.extend(
                chart_illustrations
                    .range(..row_number)
                    .map(|(chart_row, _)| *chart_row),
            );
            earlier_rows.extend(
                drawing_texts
                    .range(..row_number)
                    .map(|(text_row, _)| *text_row),
            );
            for image_row in earlier_rows {
                let row_images = illustrations.remove(&image_row).unwrap_or_default();
                let row_charts = chart_illustrations.remove(&image_row).unwrap_or_default();
                let row_drawing_texts = drawing_texts.remove(&image_row).unwrap_or_default();
                if row_images.is_empty() && row_charts.is_empty() && row_drawing_texts.is_empty() {
                    continue;
                }
                if !row_images.is_empty() {
                    total_rows += 1;
                    if total_rows > MAX_ROWS {
                        return Err(
                            "The spreadsheet contains too many non-empty rows to read".into()
                        );
                    }
                    if rendered_rows == 0 {
                        output.push_str(
                            "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                        );
                    }
                    render_image_row(&mut output, image_row, &row_images)?;
                    rendered_rows += 1;
                }
                if !row_drawing_texts.is_empty() {
                    total_rows += 1;
                    if total_rows > MAX_ROWS {
                        return Err(
                            "The spreadsheet contains too many non-empty rows to read".into()
                        );
                    }
                    if rendered_rows == 0 {
                        output.push_str(
                            "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                        );
                    }
                    render_drawing_text_row(&mut output, image_row, &row_drawing_texts)?;
                    rendered_rows += 1;
                }
                if !row_charts.is_empty() {
                    total_rows += 1;
                    if total_rows > MAX_ROWS {
                        return Err(
                            "The spreadsheet contains too many non-empty rows to read".into()
                        );
                    }
                    if rendered_rows == 0 {
                        output.push_str(
                            "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                        );
                    }
                    render_chart_row(&mut output, image_row, &row_charts)?;
                    rendered_rows += 1;
                }
            }
            let mut cells = Vec::new();
            let mut implicit_column = 0_usize;
            for cell in row.children().filter(|node| is_main_node(*node, "c")) {
                total_cells += 1;
                if total_cells > MAX_CELLS {
                    return Err("The spreadsheet contains too many cells to read".into());
                }
                implicit_column = implicit_column.saturating_add(1);
                let reference = cell
                    .attribute("r")
                    .filter(|reference| valid_cell_reference(reference))
                    .map(str::to_ascii_uppercase)
                    .unwrap_or_else(|| format!("{}{}", column_name(implicit_column), row_number));
                let value = cell_value(cell, &shared_strings, &cell_formats, date_1904)?;
                let merge_range = merged.get(&reference).cloned();
                if value.text.is_empty() && value.formula.is_none() && merge_range.is_none() {
                    continue;
                }
                cells.push((reference, merge_range, value));
            }
            let row_images = illustrations.remove(&row_number).unwrap_or_default();
            let row_charts = chart_illustrations.remove(&row_number).unwrap_or_default();
            let row_drawing_texts = drawing_texts.remove(&row_number).unwrap_or_default();
            if cells.is_empty() && row_images.is_empty() {
                if !row_drawing_texts.is_empty() {
                    total_rows += 1;
                    if total_rows > MAX_ROWS {
                        return Err(
                            "The spreadsheet contains too many non-empty rows to read".into()
                        );
                    }
                    if rendered_rows == 0 {
                        output.push_str(
                            "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                        );
                    }
                    render_drawing_text_row(&mut output, row_number, &row_drawing_texts)?;
                    rendered_rows += 1;
                }
                if !row_charts.is_empty() {
                    total_rows += 1;
                    if total_rows > MAX_ROWS {
                        return Err(
                            "The spreadsheet contains too many non-empty rows to read".into()
                        );
                    }
                    if rendered_rows == 0 {
                        output.push_str(
                            "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                        );
                    }
                    render_chart_row(&mut output, row_number, &row_charts)?;
                    rendered_rows += 1;
                }
                continue;
            }
            total_rows += 1;
            if total_rows > MAX_ROWS {
                return Err("The spreadsheet contains too many non-empty rows to read".into());
            }
            if rendered_rows == 0 {
                output.push_str("<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>");
            }
            output.push_str("<tr><th scope=\"row\">");
            output.push_str(&row_number.to_string());
            output.push_str("</th><td>");
            for (cell_index, (reference, merge_range, value)) in cells.iter().enumerate() {
                if cell_index != 0 {
                    output.push_str("<br/>");
                }
                let anchor = format!("s{sheet_index}-{reference}");
                output.push_str("<span id=\"");
                escape_into(&mut output, &anchor);
                output.push_str("\"><strong>");
                escape_into(
                    &mut output,
                    merge_range.as_deref().unwrap_or(reference.as_str()),
                );
                output.push_str(":</strong> ");
                if let Some(link) = links.get(reference) {
                    match link {
                        CellLink::External(url) => {
                            output.push_str("<a href=\"");
                            escape_into(&mut output, url);
                            output.push_str("\">");
                        }
                        CellLink::Internal(target) => {
                            output.push_str("<a href=\"#");
                            escape_into(&mut output, target);
                            output.push_str("\">");
                        }
                    }
                }
                escape_into(&mut output, &value.text);
                if links.contains_key(reference) {
                    output.push_str("</a>");
                }
                if let Some(formula) = &value.formula {
                    output.push_str(" <small><em>Formula: ");
                    escape_into(&mut output, formula);
                    output.push_str("</em></small>");
                }
                output.push_str("</span>");
                ensure_output_limit(&output)?;
            }
            for (image_index, image) in row_images.iter().enumerate() {
                if !cells.is_empty() || image_index != 0 {
                    output.push_str("<br/>");
                }
                output.push_str("<img src=\"");
                escape_into(&mut output, &image.path);
                output.push_str("\" alt=\"");
                escape_into(&mut output, &image.alt);
                output.push_str("\"/>");
            }
            output.push_str("</td></tr>");
            rendered_rows += 1;
            if !row_drawing_texts.is_empty() {
                total_rows += 1;
                if total_rows > MAX_ROWS {
                    return Err("The spreadsheet contains too many non-empty rows to read".into());
                }
                render_drawing_text_row(&mut output, row_number, &row_drawing_texts)?;
                rendered_rows += 1;
            }
            if !row_charts.is_empty() {
                total_rows += 1;
                if total_rows > MAX_ROWS {
                    return Err("The spreadsheet contains too many non-empty rows to read".into());
                }
                render_chart_row(&mut output, row_number, &row_charts)?;
                rendered_rows += 1;
            }
        }
        let mut remaining_rows: BTreeSet<_> = illustrations.keys().copied().collect();
        remaining_rows.extend(chart_illustrations.keys().copied());
        remaining_rows.extend(drawing_texts.keys().copied());
        for image_row in remaining_rows {
            let row_images = illustrations.remove(&image_row).unwrap_or_default();
            let row_charts = chart_illustrations.remove(&image_row).unwrap_or_default();
            let row_drawing_texts = drawing_texts.remove(&image_row).unwrap_or_default();
            if !row_images.is_empty() {
                total_rows += 1;
                if total_rows > MAX_ROWS {
                    return Err("The spreadsheet contains too many non-empty rows to read".into());
                }
                if rendered_rows == 0 {
                    output.push_str(
                        "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                    );
                }
                render_image_row(&mut output, image_row, &row_images)?;
                rendered_rows += 1;
            }
            if !row_drawing_texts.is_empty() {
                total_rows += 1;
                if total_rows > MAX_ROWS {
                    return Err("The spreadsheet contains too many non-empty rows to read".into());
                }
                if rendered_rows == 0 {
                    output.push_str(
                        "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                    );
                }
                render_drawing_text_row(&mut output, image_row, &row_drawing_texts)?;
                rendered_rows += 1;
            }
            if !row_charts.is_empty() {
                total_rows += 1;
                if total_rows > MAX_ROWS {
                    return Err("The spreadsheet contains too many non-empty rows to read".into());
                }
                if rendered_rows == 0 {
                    output.push_str(
                        "<tr><th scope=\"col\">Row</th><th scope=\"col\">Cells</th></tr>",
                    );
                }
                render_chart_row(&mut output, image_row, &row_charts)?;
                rendered_rows += 1;
            }
        }
        output.push_str("</tbody></table>");
        if rendered_rows == 0 {
            output.push_str("<p>This worksheet has no supported cell values.</p>");
        }
        output.push_str("</section>");
        ensure_output_limit(&output)?;
    }
    output.push_str("</body></html>");
    ensure_output_limit(&output)?;
    let mut document = crate::loose::html_document(&output, &title)?;
    document.title = title;
    document.author = author;
    document.metadata.description = description;
    document.metadata.keywords = keywords.into_iter().collect();
    document.metadata.language = language;
    document.toc = toc;
    document.resources = images;
    Ok(document)
}

struct CellValue {
    text: String,
    formula: Option<String>,
}

struct Relationship {
    kind: String,
    target: String,
    external: bool,
}

fn cell_value(
    cell: Node<'_, '_>,
    strings: &[String],
    formats: &CellFormats,
    date_1904: bool,
) -> Result<CellValue> {
    let kind = cell.attribute("t").unwrap_or("n");
    let format_index = cell
        .attribute("s")
        .map(|index| {
            index
                .parse::<usize>()
                .map_err(|_| "A spreadsheet cell has an invalid style index")
        })
        .transpose()?;
    let format = match format_index {
        Some(index) if formats.formats.is_empty() && index == 0 => CellFormat::default(),
        Some(index) => formats
            .get(index)
            .ok_or("A spreadsheet cell refers to a missing style")?,
        None => CellFormat::default(),
    }
    .numeric;
    let value = cell.children().find(|node| is_main_node(*node, "v"));
    let formula = cell
        .children()
        .find(|node| is_main_node(*node, "f"))
        .and_then(|node| node.text())
        .map(str::trim)
        .filter(|formula| !formula.is_empty())
        .map(|formula| format!("={formula}"));
    let text = match kind {
        "s" => {
            let index = value
                .and_then(|node| node.text())
                .and_then(|value| value.parse::<usize>().ok())
                .ok_or("A shared-string cell has an invalid index")?;
            strings
                .get(index)
                .ok_or("A shared-string cell is outside the shared-string table")?
                .clone()
        }
        "inlineStr" => cell
            .children()
            .find(|node| is_main_node(*node, "is"))
            .map(rich_text)
            .unwrap_or_default(),
        "b" => match value.and_then(|node| node.text()).map(str::trim) {
            Some("0") => "FALSE".to_owned(),
            Some("1") => "TRUE".to_owned(),
            _ => return Err("A boolean spreadsheet cell has an invalid value".into()),
        },
        "str" | "e" | "d" => value
            .and_then(|node| node.text())
            .unwrap_or_default()
            .to_owned(),
        _ => value
            .and_then(|node| node.text())
            .unwrap_or_default()
            .to_owned(),
    };
    if text.len() > MAX_CELL_TEXT_BYTES {
        return Err("A spreadsheet cell exceeds the 64 KiB text limit".into());
    }
    let text = if text.is_empty() {
        formula.clone().unwrap_or_default()
    } else {
        text
    };
    let text = if matches!(kind, "n" | "") {
        format_numeric_value(&text, format, date_1904)
    } else {
        text
    };
    Ok(CellValue { text, formula })
}

fn parse_cell_formats(xml: &str) -> Result<CellFormats> {
    let document = parse_xml(xml)?;
    let root = document.root_element();
    if !is_main_node(root, "styleSheet") {
        return Err("The spreadsheet styles have an unsupported XML namespace".into());
    }
    let mut formats = CellFormats::default();
    if let Some(number_formats) = root.children().find(|node| is_main_node(*node, "numFmts")) {
        for node in number_formats
            .children()
            .filter(|node| is_main_node(*node, "numFmt"))
        {
            if formats.custom.len() >= MAX_NUMBER_FORMATS {
                return Err("The spreadsheet defines too many number formats".into());
            }
            let id = node
                .attribute("numFmtId")
                .and_then(|id| id.parse::<u32>().ok())
                .ok_or("A spreadsheet number format has an invalid ID")?;
            if id < 164 {
                return Err("A custom spreadsheet number format uses a reserved ID".into());
            }
            let code = node
                .attribute("formatCode")
                .ok_or("A spreadsheet number format has no code")?;
            if code.len() > 255 {
                return Err("A spreadsheet number format exceeds the 255-byte limit".into());
            }
            if formats
                .custom
                .insert(id, classify_number_format(code))
                .is_some()
            {
                return Err("The spreadsheet contains duplicate number-format IDs".into());
            }
        }
    }
    let style_formats = root
        .children()
        .find(|node| is_main_node(*node, "cellStyleXfs"))
        .map(|style_xfs| {
            style_xfs
                .children()
                .filter(|node| is_main_node(*node, "xf"))
                .map(|node| {
                    let id = node
                        .attribute("numFmtId")
                        .map(str::parse::<u32>)
                        .transpose()
                        .map_err(|_| "A spreadsheet base style has an invalid number-format ID")
                        .map(|id| id.unwrap_or(0))?;
                    let apply = node
                        .attribute("applyNumberFormat")
                        .map(parse_ooxml_bool)
                        .transpose()?
                        .unwrap_or(true);
                    Ok(if apply { id } else { 0 })
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    if style_formats.len() > MAX_CELL_STYLES {
        return Err("The spreadsheet defines too many base styles".into());
    }
    if let Some(cell_xfs) = root.children().find(|node| is_main_node(*node, "cellXfs")) {
        for node in cell_xfs.children().filter(|node| is_main_node(*node, "xf")) {
            if formats.formats.len() >= MAX_CELL_STYLES {
                return Err("The spreadsheet defines too many cell styles".into());
            }
            let inherited_id = node
                .attribute("xfId")
                .map(str::parse::<usize>)
                .transpose()
                .map_err(|_| "A spreadsheet cell style has an invalid base-style ID")?
                .unwrap_or(0);
            let inherited_format = if style_formats.is_empty() && inherited_id == 0 {
                0
            } else {
                *style_formats
                    .get(inherited_id)
                    .ok_or("A spreadsheet cell style refers to a missing base style")?
            };
            let id = node
                .attribute("numFmtId")
                .map(str::parse::<u32>)
                .transpose()
                .map_err(|_| "A spreadsheet cell style has an invalid number-format ID")?;
            let apply_number_format = node
                .attribute("applyNumberFormat")
                .map(|value| match value {
                    "0" | "false" | "FALSE" => Ok(false),
                    "1" | "true" | "TRUE" => Ok(true),
                    _ => Err("A spreadsheet cell style has an invalid applyNumberFormat value"),
                })
                .transpose()?;
            // In cellXfs, applyNumberFormat defaults to false: the cell style's
            // number format remains in effect unless the cell xf explicitly
            // opts into its own numFmtId.
            let id = if apply_number_format == Some(true) {
                id.unwrap_or(inherited_format)
            } else {
                inherited_format
            };
            formats.formats.push(CellFormat {
                numeric: formats
                    .custom
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| built_in_number_format(id)),
            });
        }
    }
    Ok(formats)
}

fn built_in_number_format(id: u32) -> NumericFormat {
    match id {
        1 => NumericFormat::Fixed {
            decimals: 0,
            grouping: false,
            negative_parentheses: false,
        },
        2 => NumericFormat::Fixed {
            decimals: 2,
            grouping: false,
            negative_parentheses: false,
        },
        3 => NumericFormat::Fixed {
            decimals: 0,
            grouping: true,
            negative_parentheses: false,
        },
        4 => NumericFormat::Fixed {
            decimals: 2,
            grouping: true,
            negative_parentheses: false,
        },
        37 | 38 => NumericFormat::Fixed {
            decimals: 0,
            grouping: true,
            negative_parentheses: true,
        },
        39 | 40 => NumericFormat::Fixed {
            decimals: 2,
            grouping: true,
            negative_parentheses: true,
        },
        9 => NumericFormat::Percent {
            decimals: 0,
            negative_parentheses: false,
        },
        10 => NumericFormat::Percent {
            decimals: 2,
            negative_parentheses: false,
        },
        14..=17 => NumericFormat::Date,
        18 | 19 => NumericFormat::Time {
            seconds: id == 19,
            elapsed: false,
            am_pm: true,
        },
        20 | 21 | 46 => NumericFormat::Time {
            seconds: matches!(id, 21 | 46),
            elapsed: id == 46,
            am_pm: false,
        },
        45 => NumericFormat::MinuteSecond,
        22 => NumericFormat::DateTime {
            seconds: false,
            am_pm: false,
        },
        49 => NumericFormat::Text,
        _ => NumericFormat::General,
    }
}

fn classify_number_format(code: &str) -> NumericFormat {
    let sections = number_format_sections(code);
    let (section, elapsed) = sections
        .first()
        .map_or(("".to_owned(), false), |(s, e)| (s.clone(), *e));
    let negative_parentheses = sections
        .get(1)
        .is_some_and(|(section, _)| section.contains('(') && section.contains(')'));
    if section.contains("e+") || section.contains("e-") {
        return NumericFormat::General;
    }
    let has_time = section.contains('h') || section.contains('s');
    // `m` is a month unless an hour/second token makes it a minute. Excel
    // uses the same token for both, so `mm:ss` is a time, not a date.
    let has_date = section.contains('y')
        || section.contains('d')
        || section.contains('m') && !has_time && !elapsed;
    if has_date {
        return if has_time {
            NumericFormat::DateTime {
                seconds: section.contains('s'),
                am_pm: section.contains("am/pm") || section.contains("a/p"),
            }
        } else {
            NumericFormat::Date
        };
    }
    if section.contains('h') || elapsed {
        return NumericFormat::Time {
            seconds: section.contains('s'),
            elapsed,
            am_pm: section.contains("am/pm") || section.contains("a/p"),
        };
    }
    if section.contains('m') && section.contains('s') {
        return NumericFormat::MinuteSecond;
    }
    if has_time {
        return NumericFormat::General;
    }
    if section.contains('@') {
        return NumericFormat::Text;
    }
    let number = section.split_once('.');
    let decimals = number.map_or(0, |(_, fraction)| {
        fraction
            .chars()
            .take_while(|ch| matches!(ch, '0' | '#' | '?'))
            .count()
            .min(15)
    });
    if section.contains('%') {
        return NumericFormat::Percent {
            decimals,
            negative_parentheses,
        };
    }
    let integer = number.map_or(section.as_str(), |(integer, _)| integer);
    if integer.chars().any(|ch| matches!(ch, '0' | '#' | '?')) {
        NumericFormat::Fixed {
            decimals,
            grouping: integer.contains(','),
            negative_parentheses,
        }
    } else {
        NumericFormat::General
    }
}

fn number_format_sections(code: &str) -> Vec<(String, bool)> {
    let mut sections = vec![(String::new(), false)];
    let mut chars = code.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' if !quoted => {
                let mut bracket = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    bracket.push(next.to_ascii_lowercase());
                }
                if bracket.chars().all(|next| matches!(next, 'h' | 'm' | 's'))
                    && bracket.contains('h')
                {
                    let (section, elapsed) = sections.last_mut().expect("one format section");
                    section.push_str(" h ");
                    *elapsed = true;
                }
            }
            ';' if !quoted => {
                if sections.len() < 4 {
                    sections.push((String::new(), false));
                }
            }
            _ if !quoted => sections
                .last_mut()
                .expect("one format section")
                .0
                .push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    sections
}

fn format_numeric_value(value: &str, format: NumericFormat, date_1904: bool) -> String {
    let Ok(number) = value.trim().parse::<f64>() else {
        return value.to_owned();
    };
    if !number.is_finite() {
        return value.to_owned();
    }
    match format {
        NumericFormat::Fixed {
            decimals,
            grouping,
            negative_parentheses,
        } => {
            let parenthesized = number < 0.0 && negative_parentheses;
            let number = if parenthesized { number.abs() } else { number };
            let text = format!("{:.*}", decimals, number);
            let text = if grouping { group_decimal(&text) } else { text };
            if parenthesized {
                format!("({text})")
            } else {
                text
            }
        }
        NumericFormat::Percent {
            decimals,
            negative_parentheses,
        } => {
            let parenthesized = number < 0.0 && negative_parentheses;
            let number = if parenthesized { number.abs() } else { number };
            let text = format!("{:.*}%", decimals, number * 100.0);
            if parenthesized {
                format!("({text})")
            } else {
                text
            }
        }
        NumericFormat::Date => excel_date(number, date_1904)
            .map(|(year, month, day, _)| format!("{year:04}-{month:02}-{day:02}"))
            .unwrap_or_else(|| value.to_owned()),
        NumericFormat::DateTime {
            seconds: show_seconds,
            am_pm,
        } => excel_date(number, date_1904)
            .map(|(year, month, day, seconds)| {
                format!(
                    "{year:04}-{month:02}-{day:02} {}",
                    clock_time_parts(seconds / 3600, seconds, false, am_pm, show_seconds)
                )
            })
            .unwrap_or_else(|| value.to_owned()),
        NumericFormat::Time {
            seconds: show_seconds,
            elapsed,
            am_pm,
        } => excel_time(number, elapsed)
            .map(|(hours, seconds)| clock_time_parts(hours, seconds, elapsed, am_pm, show_seconds))
            .unwrap_or_else(|| value.to_owned()),
        NumericFormat::MinuteSecond => excel_day_time(number)
            .map(|(_, seconds)| format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60))
            .unwrap_or_else(|| value.to_owned()),
        NumericFormat::General | NumericFormat::Text => value.to_owned(),
    }
}

fn group_decimal(value: &str) -> String {
    let (sign, unsigned) = value
        .strip_prefix('-')
        .map_or(("", value), |unsigned| ("-", unsigned));
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let mut grouped = String::with_capacity(value.len() + integer.len() / 3);
    grouped.push_str(sign);
    for (index, ch) in integer.chars().enumerate() {
        if index > 0 && (integer.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if !fraction.is_empty() {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    grouped
}

fn excel_date(value: f64, date_1904: bool) -> Option<(i32, u32, u32, u32)> {
    let (serial_days, seconds) = excel_day_time(value)?;
    let serial_days = i64::from(serial_days);
    if !date_1904 && serial_days == 60 {
        return Some((1900, 2, 29, seconds));
    }
    let days = if date_1904 {
        days_from_civil(1904, 1, 1).checked_add(serial_days)?
    } else {
        let corrected = if serial_days > 60 {
            serial_days.checked_sub(1)?
        } else {
            serial_days
        };
        days_from_civil(1899, 12, 31).checked_add(corrected)?
    };
    let (year, month, day) = civil_from_days(days);
    (1..=9999)
        .contains(&year)
        .then_some((year, month, day, seconds))
}

fn excel_time(value: f64, elapsed: bool) -> Option<(u32, u32)> {
    let (days, seconds) = excel_day_time(value)?;
    let hours = if elapsed {
        days.checked_mul(24)?.checked_add(seconds / 3600)?
    } else {
        seconds / 3600
    };
    Some((hours, seconds))
}

fn excel_day_time(value: f64) -> Option<(u32, u32)> {
    if !(0.0..=3_000_000.0).contains(&value) {
        return None;
    }
    let mut days = value.floor() as u32;
    let fraction = value - f64::from(days);
    let mut seconds = (fraction * 86_400.0).round() as u32;
    if seconds == 86_400 {
        days = days.checked_add(1)?;
        seconds = 0;
    }
    Some((days, seconds))
}

fn clock_time_parts(
    hours: u32,
    seconds_of_day: u32,
    elapsed: bool,
    am_pm: bool,
    show_seconds: bool,
) -> String {
    let minute = seconds_of_day / 60 % 60;
    let second = seconds_of_day % 60;
    if am_pm {
        let hour = match hours % 24 % 12 {
            0 => 12,
            hour => hour,
        };
        let marker = if hours % 24 < 12 { "AM" } else { "PM" };
        if show_seconds {
            format!("{hour:02}:{minute:02}:{second:02} {marker}")
        } else {
            format!("{hour:02}:{minute:02} {marker}")
        }
    } else {
        let hour = if elapsed { hours } else { hours % 24 };
        if show_seconds {
            format!("{hour:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour:02}:{minute:02}")
        }
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = month as i32;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i32 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    i64::from(era * 146_097 + day_of_era - 719_468)
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = (days - era * 146_097) as i32;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era as i32 * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

fn merged_ranges(sheet: &Xml<'_>) -> Result<HashMap<String, String>> {
    let Some(merges) = sheet
        .root_element()
        .children()
        .find(|node| is_main_node(*node, "mergeCells"))
    else {
        return Ok(HashMap::new());
    };
    let mut by_anchor = HashMap::new();
    let mut coordinates = Vec::new();
    for node in merges
        .children()
        .filter(|node| is_main_node(*node, "mergeCell"))
    {
        if by_anchor.len() >= MAX_MERGED_RANGES {
            return Err("The worksheet contains too many merged ranges".into());
        }
        let reference = node
            .attribute("ref")
            .ok_or("A merged worksheet range has no cell reference")?;
        let (first, last) = reference.split_once(':').unwrap_or((reference, reference));
        if !valid_cell_reference(first) || !valid_cell_reference(last) {
            return Err("A merged worksheet range has an invalid cell reference".into());
        }
        let (first_column, first_row) =
            cell_coordinates(first).ok_or("A merged worksheet range has an invalid start cell")?;
        let (last_column, last_row) =
            cell_coordinates(last).ok_or("A merged worksheet range has an invalid end cell")?;
        if first_column > last_column || first_row > last_row {
            return Err("A merged worksheet range is reversed".into());
        }
        if coordinates.iter().any(
            |(old_first_column, old_first_row, old_last_column, old_last_row)| {
                first_column <= *old_last_column
                    && last_column >= *old_first_column
                    && first_row <= *old_last_row
                    && last_row >= *old_first_row
            },
        ) {
            return Err("Merged worksheet ranges overlap".into());
        }
        coordinates.push((first_column, first_row, last_column, last_row));
        let anchor = cell_reference(first_column, first_row);
        let end = cell_reference(last_column, last_row);
        let display = if anchor == end {
            anchor.clone()
        } else {
            format!("{anchor}:{end}")
        };
        if by_anchor.insert(anchor, display).is_some() {
            return Err("Merged worksheet ranges share a top-left cell".into());
        }
    }
    Ok(by_anchor)
}

fn cell_coordinates(reference: &str) -> Option<(u32, u32)> {
    if !valid_cell_reference(reference) {
        return None;
    }
    let mut column = 0_u32;
    let mut offset = 0;
    for byte in reference.bytes() {
        if !byte.is_ascii_alphabetic() {
            break;
        }
        column = column
            .checked_mul(26)?
            .checked_add(u32::from(byte.to_ascii_uppercase() - b'A' + 1))?;
        offset += 1;
    }
    let row = reference.get(offset..)?.parse::<u32>().ok()?;
    Some((column, row))
}

fn cell_reference(column: u32, row: u32) -> String {
    format!("{}{}", column_name(column as usize), row)
}

fn parse_shared_strings(xml: &str) -> Result<Vec<String>> {
    let document = parse_xml(xml)?;
    if !is_main_node(document.root_element(), "sst") {
        return Err("The shared-string table has an unsupported XML namespace".into());
    }
    let mut strings = Vec::new();
    for item in document
        .root_element()
        .children()
        .filter(|node| is_main_node(*node, "si"))
    {
        strings.push(rich_text(item));
        if strings.len() > MAX_CELLS {
            return Err("The shared-string table contains too many strings".into());
        }
    }
    Ok(strings)
}

fn rich_text(node: Node<'_, '_>) -> String {
    let mut text = String::new();
    for part in node.descendants().filter(|child| {
        is_main_node(*child, "t")
            && !child
                .ancestors()
                .any(|ancestor| is_main_node(ancestor, "rPh"))
    }) {
        if let Some(value) = part.text() {
            text.push_str(value);
        }
    }
    text
}

fn sheet_links<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
    sheet_path: &str,
    sheet: &Xml<'_>,
    sheet_index: usize,
    sheet_ids: &HashMap<String, usize>,
) -> Result<HashMap<String, CellLink>> {
    let rels_path = relationships_name(sheet_path);
    if !parts.contains_key(&rels_path) {
        return Ok(HashMap::new());
    }
    let rels_xml = read_xml_part(zip, parts, &rels_path, MAX_PART_BYTES)?;
    let rels = relationships(&rels_xml, sheet_path)?;
    let mut links = HashMap::new();
    for node in sheet
        .descendants()
        .filter(|node| is_main_node(*node, "hyperlink"))
    {
        let Some(reference) = node.attribute("ref") else {
            continue;
        };
        let Some(reference) = reference
            .split(':')
            .next()
            .filter(|r| valid_cell_reference(r))
        else {
            continue;
        };
        let reference = reference.to_ascii_uppercase();
        let destination = if let Some(location) = node.attribute("location") {
            internal_location(location, sheet_index, sheet_ids)
        } else if let Some(id) = node
            .attribute((OFFICE_REL, "id"))
            .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
        {
            let Some(relation) = rels
                .get(id)
                .filter(|relation| relation.kind.ends_with("/hyperlink") && relation.external)
            else {
                continue;
            };
            safe_external_link(&relation.target).map(CellLink::External)
        } else {
            None
        };
        if let Some(destination) = destination {
            links.insert(reference, destination);
        }
    }
    Ok(links)
}

fn sheet_illustrations<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
    sheet_path: &str,
    sheet: &Xml<'_>,
    date_1904: bool,
    image_paths: &mut HashMap<String, String>,
    images: &mut BTreeMap<String, Vec<u8>>,
    image_bytes: &mut usize,
    drawing_anchor_count: &mut usize,
    chart_count: &mut usize,
    chart_point_count: &mut usize,
    smartart_count: &mut usize,
) -> Result<(
    BTreeMap<usize, Vec<WorksheetImage>>,
    BTreeMap<usize, Vec<WorksheetChart>>,
    BTreeMap<usize, Vec<WorksheetDrawingText>>,
)> {
    let sheet_rels_path = relationships_name(sheet_path);
    if !parts.contains_key(&sheet_rels_path) {
        return Ok((BTreeMap::new(), BTreeMap::new(), BTreeMap::new()));
    }
    let Ok(sheet_rels_xml) = read_xml_part(zip, parts, &sheet_rels_path, MAX_PART_BYTES) else {
        return Ok((BTreeMap::new(), BTreeMap::new(), BTreeMap::new()));
    };
    let Ok(sheet_rels) = relationships(&sheet_rels_xml, sheet_path) else {
        return Ok((BTreeMap::new(), BTreeMap::new(), BTreeMap::new()));
    };
    let mut illustrations = BTreeMap::<usize, Vec<WorksheetImage>>::new();
    let mut charts = BTreeMap::<usize, Vec<WorksheetChart>>::new();
    let mut drawing_texts = BTreeMap::<usize, Vec<WorksheetDrawingText>>::new();
    let mut drawing_count = 0_usize;
    'drawings: for node in sheet
        .descendants()
        .filter(|node| is_main_node(*node, "drawing"))
    {
        if drawing_count >= MAX_DRAWINGS_PER_SHEET {
            break;
        }
        drawing_count += 1;
        let Some(id) = node
            .attribute((OFFICE_REL, "id"))
            .or_else(|| node.attribute((STRICT_OFFICE_REL, "id")))
        else {
            continue;
        };
        let Some(drawing) = sheet_rels
            .get(id)
            .filter(|relation| relation.kind.ends_with("/drawing") && !relation.external)
        else {
            continue;
        };
        if !parts.contains_key(&drawing.target) {
            continue;
        }
        let Ok(drawing_xml) = read_xml_part(zip, parts, &drawing.target, MAX_PART_BYTES) else {
            continue;
        };
        let Ok(drawing_document) = parse_xml(&drawing_xml) else {
            continue;
        };
        if !is_sheet_drawing_node(drawing_document.root_element(), "wsDr") {
            continue;
        }
        let drawing_rels_path = relationships_name(&drawing.target);
        let drawing_rels = if parts.contains_key(&drawing_rels_path) {
            let Ok(xml) = read_xml_part(zip, parts, &drawing_rels_path, MAX_PART_BYTES) else {
                continue;
            };
            let Ok(rels) = relationships(&xml, &drawing.target) else {
                continue;
            };
            rels
        } else {
            BTreeMap::new()
        };

        for anchor in drawing_document.root_element().children().filter(|node| {
            is_sheet_drawing_node(*node, "oneCellAnchor")
                || is_sheet_drawing_node(*node, "twoCellAnchor")
        }) {
            let Some((row, column)) = anchor_origin(anchor) else {
                continue;
            };
            if let Some(picture) = anchor
                .children()
                .find(|child| is_sheet_drawing_node(*child, "pic"))
            {
                if *drawing_anchor_count >= MAX_DRAWING_ANCHORS {
                    break 'drawings;
                }
                *drawing_anchor_count += 1;
                let Some(relation_id) = picture
                    .descendants()
                    .find(|child| is_drawing_node(*child, "blip"))
                    .and_then(|child| {
                        child
                            .attribute((OFFICE_REL, "embed"))
                            .or_else(|| child.attribute((STRICT_OFFICE_REL, "embed")))
                    })
                else {
                    continue;
                };
                let Some(image_relation) = drawing_rels
                    .get(relation_id)
                    .filter(|relation| relation.kind.ends_with("/image") && !relation.external)
                else {
                    continue;
                };
                let path = if let Some(path) = image_paths.get(&image_relation.target) {
                    path.clone()
                } else {
                    if images.len() >= MAX_IMAGES {
                        continue;
                    }
                    let Ok(bytes) =
                        read_binary_part(zip, parts, &image_relation.target, MAX_IMAGE_BYTES)
                    else {
                        continue;
                    };
                    let Some(extension) = raster_image_extension(&bytes) else {
                        continue;
                    };
                    let Some(total) = image_bytes.checked_add(bytes.len()) else {
                        continue;
                    };
                    if total > MAX_TOTAL_IMAGE_BYTES {
                        continue;
                    }
                    let path = format!("xlsx-images/image-{}.{}", images.len() + 1, extension);
                    *image_bytes = total;
                    images.insert(path.clone(), bytes);
                    image_paths.insert(image_relation.target.clone(), path.clone());
                    path
                };
                let alt = picture_alt(picture);
                illustrations
                    .entry(row)
                    .or_default()
                    .push(WorksheetImage { column, path, alt });
            } else if let Some(graphic_frame) = anchor
                .children()
                .find(|child| is_sheet_drawing_node(*child, "graphicFrame"))
            {
                if *drawing_anchor_count >= MAX_DRAWING_ANCHORS {
                    continue;
                }
                *drawing_anchor_count += 1;
                let chart_relation_id = graphic_frame
                    .descendants()
                    .find(|child| is_chart_node(*child, "chart"))
                    .and_then(|child| {
                        child
                            .attribute((OFFICE_REL, "id"))
                            .or_else(|| child.attribute((STRICT_OFFICE_REL, "id")))
                    });
                if let Some(chart_relation) = chart_relation_id
                    .and_then(|id| drawing_rels.get(id))
                    .filter(|relation| relation.kind.ends_with("/chart") && !relation.external)
                {
                    if *chart_count >= MAX_CHARTS {
                        continue;
                    }
                    let Ok(chart_xml) =
                        read_xml_part(zip, parts, &chart_relation.target, MAX_PART_BYTES)
                    else {
                        continue;
                    };
                    let Ok(Some(chart)) = chart_summary(&chart_xml, chart_point_count, date_1904)
                    else {
                        continue;
                    };
                    *chart_count += 1;
                    charts.entry(row).or_default().push(chart);
                } else if is_smartart_frame(graphic_frame) {
                    if *smartart_count >= MAX_SMARTART_DIAGRAMS {
                        continue;
                    }
                    *smartart_count += 1;
                    for (depth, text) in
                        worksheet_smartart_texts(graphic_frame, &drawing_rels, zip, parts)
                    {
                        drawing_texts
                            .entry(row)
                            .or_default()
                            .push(WorksheetDrawingText {
                                column,
                                text: format!("SmartArt: {text}"),
                                hierarchy_depth: depth,
                            });
                    }
                }
            } else if let Some(shape) = anchor
                .children()
                .find(|child| is_sheet_drawing_node(*child, "sp"))
            {
                if *drawing_anchor_count >= MAX_DRAWING_ANCHORS {
                    break 'drawings;
                }
                *drawing_anchor_count += 1;
                if let Some(text) = worksheet_shape_text(shape) {
                    drawing_texts
                        .entry(row)
                        .or_default()
                        .push(WorksheetDrawingText {
                            column,
                            text,
                            hierarchy_depth: 0,
                        });
                }
            }
        }
    }
    for row_images in illustrations.values_mut() {
        row_images.sort_by_key(|image| image.column);
    }
    for row_texts in drawing_texts.values_mut() {
        row_texts.sort_by_key(|drawing| drawing.column);
    }
    Ok((illustrations, charts, drawing_texts))
}

fn is_diagram_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((DIAGRAM_NS, local)) || node.has_tag_name((STRICT_DIAGRAM_NS, local))
}

fn is_smartart_frame(frame: Node<'_, '_>) -> bool {
    frame.descendants().any(|node| {
        is_drawing_node(node, "graphicData")
            && node
                .attribute("uri")
                .is_some_and(|uri| uri.ends_with("/diagram"))
    })
}

fn worksheet_smartart_texts<R: Read + Seek>(
    frame: Node<'_, '_>,
    drawing_relationships: &BTreeMap<String, Relationship>,
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
) -> Vec<(u8, String)> {
    let Some(relationship_id) = frame
        .descendants()
        .find(|node| is_diagram_node(*node, "relIds"))
        .and_then(|node| {
            node.attribute((OFFICE_REL, "dm"))
                .or_else(|| node.attribute((STRICT_OFFICE_REL, "dm")))
        })
    else {
        return Vec::new();
    };
    let Some(relation) = drawing_relationships
        .get(relationship_id)
        .filter(|relation| relation.kind.ends_with("/diagramData") && !relation.external)
    else {
        return Vec::new();
    };
    let Ok(xml) = read_xml_part(zip, parts, &relation.target, MAX_PART_BYTES) else {
        return Vec::new();
    };
    let Ok(document) = parse_xml(&xml) else {
        return Vec::new();
    };
    let root = document.root_element();
    if !is_diagram_node(root, "dataModel") {
        return Vec::new();
    }
    let Some(points) = root
        .descendants()
        .find(|node| is_diagram_node(*node, "ptLst"))
    else {
        return Vec::new();
    };
    let point_nodes = points
        .children()
        .filter(|node| is_diagram_node(*node, "pt"))
        .take(MAX_SMARTART_POINTS)
        .collect::<Vec<_>>();
    let point_ids = point_nodes
        .iter()
        .filter_map(|node| node.attribute("modelId"))
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let mut parents = HashMap::<String, String>::new();
    let mut ambiguous_parents = HashSet::<String>::new();
    if let Some(connections) = root
        .descendants()
        .find(|node| is_diagram_node(*node, "cxnLst"))
    {
        for connection in connections
            .children()
            .filter(|node| is_diagram_node(*node, "cxn"))
            .take(MAX_SMARTART_POINTS * 2)
        {
            if connection
                .attribute("type")
                .is_some_and(|kind| kind != "parOf")
            {
                continue;
            }
            let (Some(parent), Some(child)) = (
                connection.attribute("srcId"),
                connection.attribute("destId"),
            ) else {
                continue;
            };
            if parent == child
                || parent.len() > 128
                || child.len() > 128
                || !point_ids.contains(parent)
                || !point_ids.contains(child)
                || ambiguous_parents.contains(child)
            {
                continue;
            }
            if let Some(previous) = parents.get(child) {
                if previous != parent {
                    parents.remove(child);
                    ambiguous_parents.insert(child.to_owned());
                }
            } else {
                parents.insert(child.to_owned(), parent.to_owned());
            }
        }
    }
    points
        .children()
        .filter(|node| is_diagram_node(*node, "pt"))
        .take(MAX_SMARTART_POINTS)
        .filter_map(|point| {
            let text_body = point.children().find(|node| is_diagram_node(*node, "t"))?;
            let paragraphs = text_body
                .descendants()
                .filter(|node| is_drawing_node(*node, "p"))
                .filter_map(|paragraph| {
                    let raw = paragraph
                        .descendants()
                        .filter(|node| is_drawing_node(*node, "t"))
                        .filter_map(|node| node.text())
                        .collect::<Vec<_>>()
                        .concat();
                    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    (!normalized.is_empty()).then_some(normalized)
                })
                .collect::<Vec<_>>()
                .join(" · ");
            let text = clean_label(&paragraphs, MAX_SMARTART_TEXT_CHARS);
            if text.is_empty() {
                return None;
            }
            let Some(point_id) = point.attribute("modelId") else {
                return Some((0, text));
            };
            let mut depth = 0_usize;
            let mut current = point_id;
            let mut visited = HashSet::new();
            let mut cyclic = false;
            while visited.insert(current.to_owned()) {
                let Some(parent) = parents.get(current) else {
                    break;
                };
                depth += 1;
                current = parent.as_str();
                if visited.contains(current) {
                    cyclic = true;
                    break;
                }
            }
            Some((if cyclic { 0 } else { depth.min(8) as u8 }, text))
        })
        .collect()
}

fn picture_alt(picture: Node<'_, '_>) -> String {
    let properties = picture
        .descendants()
        .find(|child| is_sheet_drawing_node(*child, "cNvPr"));
    let description = properties
        .and_then(|properties| properties.attribute("descr"))
        .filter(|description| !description.trim().is_empty())
        .or_else(|| {
            properties
                .and_then(|properties| properties.attribute("title"))
                .filter(|title| !title.trim().is_empty())
        })
        .map(|description| clean_label(description, MAX_IMAGE_DESCRIPTION_CHARS))
        .filter(|description| !description.is_empty());
    description.unwrap_or_else(|| "Worksheet image".to_owned())
}

fn anchor_origin(anchor: Node<'_, '_>) -> Option<(usize, usize)> {
    let from = anchor
        .children()
        .find(|node| is_sheet_drawing_node(*node, "from"))?;
    let coordinate = |name| {
        from.children()
            .find(|node| is_sheet_drawing_node(*node, name))?
            .text()?
            .trim()
            .parse::<usize>()
            .ok()
    };
    let row = coordinate("row")?;
    let column = coordinate("col")?;
    if row >= 1_048_576 || column >= 16_384 {
        return None;
    }
    Some((row + 1, column))
}

fn render_image_row(output: &mut String, row: usize, images: &[WorksheetImage]) -> Result<()> {
    push_bounded(output, "<tr><th scope=\"row\">")?;
    push_bounded(output, &row.to_string())?;
    push_bounded(output, "</th><td>")?;
    for (index, image) in images.iter().enumerate() {
        if index != 0 {
            push_bounded(output, "<br/>")?;
        }
        push_bounded(output, "<img src=\"")?;
        escape_into(output, &image.path);
        push_bounded(output, "\" alt=\"")?;
        escape_into(output, &image.alt);
        push_bounded(output, "\"/>")?;
    }
    push_bounded(output, "</td></tr>")?;
    ensure_output_limit(output)
}

fn worksheet_shape_text(shape: Node<'_, '_>) -> Option<String> {
    let properties = shape
        .descendants()
        .find(|node| is_sheet_drawing_node(*node, "cNvPr"));
    let description = properties
        .and_then(|properties| properties.attribute("descr"))
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            properties
                .and_then(|properties| properties.attribute("title"))
                .filter(|value| !value.trim().is_empty())
        })
        .map(|value| clean_label(value, MAX_IMAGE_DESCRIPTION_CHARS));
    let text_body = shape
        .descendants()
        .find(|node| is_sheet_drawing_node(*node, "txBody"));
    let paragraphs = text_body
        .into_iter()
        .flat_map(|body| body.children().filter(|node| is_drawing_node(*node, "p")))
        .filter_map(|paragraph| {
            let raw = paragraph
                .descendants()
                .filter(|node| is_drawing_node(*node, "t"))
                .filter_map(|node| node.text())
                .collect::<Vec<_>>()
                .concat();
            let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            (!normalized.is_empty()).then_some(normalized)
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let value = match (description, paragraphs.is_empty()) {
        (Some(description), false) => format!("{description}: {paragraphs}"),
        (Some(description), true) => description,
        (None, false) => paragraphs,
        (None, true) => return None,
    };
    let value = clean_label(&value, MAX_DRAWING_TEXT_CHARS);
    (!value.is_empty()).then_some(value)
}

fn render_drawing_text_row(
    output: &mut String,
    row: usize,
    drawings: &[WorksheetDrawingText],
) -> Result<()> {
    push_bounded(output, "<tr><th scope=\"row\">Drawing · row ")?;
    push_bounded(output, &row.to_string())?;
    push_bounded(output, "</th><td>")?;
    for (index, drawing) in drawings.iter().enumerate() {
        if index != 0 {
            push_bounded(output, "<br/>")?;
        }
        let column = column_name(drawing.column.saturating_add(1));
        push_bounded(output, "<strong>")?;
        escape_into(output, &column);
        push_bounded(output, ":</strong> ")?;
        for _ in 0..drawing.hierarchy_depth {
            push_bounded(output, "&emsp;")?;
        }
        escape_into(output, &drawing.text);
    }
    push_bounded(output, "</td></tr>")?;
    ensure_output_limit(output)
}

fn chart_summary(
    xml: &str,
    chart_point_count: &mut usize,
    date_1904: bool,
) -> Result<Option<WorksheetChart>> {
    let chart = parse_xml(xml)?;
    let root = chart.root_element();
    if !is_chart_node(root, "chartSpace") {
        return Ok(None);
    }
    let title = root
        .descendants()
        .find(|node| is_chart_node(*node, "title"))
        .map(|title| {
            title
                .descendants()
                .filter(|node| is_drawing_node(*node, "t"))
                .filter_map(|node| node.text())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .map(|title| clean_label(&title, MAX_CHART_LABEL_CHARS))
        .filter(|title| !title.is_empty())
        .unwrap_or_default();

    let mut kinds = Vec::new();
    let mut series = Vec::new();
    let mut truncated = false;
    for group in root
        .descendants()
        .filter(|node| chart_kind(*node).is_some())
    {
        let kind = chart_kind(group).unwrap_or("Chart");
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
        for (series_index, node) in group
            .children()
            .filter(|node| is_chart_node(*node, "ser"))
            .enumerate()
        {
            if series.len() >= MAX_CHART_SERIES {
                break;
            }
            let name = node
                .children()
                .find(|child| is_chart_node(*child, "tx"))
                .and_then(|name| chart_series_name(name, date_1904))
                .unwrap_or_else(|| format!("Series {}", series_index + 1));
            let categories = node
                .children()
                .find(|child| is_chart_node(*child, "cat") || is_chart_node(*child, "xVal"))
                .map(|cache| chart_cache_points(cache, date_1904))
                .unwrap_or_default();
            let values = node
                .children()
                .find(|child| is_chart_node(*child, "val") || is_chart_node(*child, "yVal"))
                .map(|cache| chart_cache_points(cache, date_1904))
                .unwrap_or_default();
            let available = MAX_CHART_POINTS_PER_WORKBOOK.saturating_sub(*chart_point_count);
            let limit = MAX_CHART_POINTS.min(available);
            if values.len() > limit {
                truncated = true;
            }
            let mut points = Vec::with_capacity(values.len().min(limit));
            for (index, value) in values.into_iter().take(limit) {
                *chart_point_count += 1;
                let category = categories
                    .get(&index)
                    .cloned()
                    .unwrap_or_else(|| format!("Point {}", index + 1));
                points.push((category, value));
            }
            series.push(ChartSeries { name, points });
        }
    }
    if kinds.is_empty() {
        return Ok(None);
    }
    Ok(Some(WorksheetChart {
        title,
        kind: kinds.join(" + "),
        series,
        truncated,
    }))
}

fn chart_series_name(node: Node<'_, '_>, date_1904: bool) -> Option<String> {
    let points = chart_cache_points(node, date_1904);
    let cached = points.into_values().next();
    let value = cached.or_else(|| {
        node.descendants()
            .find(|child| is_chart_node(*child, "v"))
            .and_then(|child| child.text())
            .map(str::to_owned)
    })?;
    let value = clean_label(&value, MAX_CHART_LABEL_CHARS);
    (!value.is_empty()).then_some(value)
}

fn chart_cache_points(node: Node<'_, '_>, date_1904: bool) -> BTreeMap<usize, String> {
    let Some(cache) = node.descendants().find(|child| {
        ["strCache", "numCache", "strLit", "numLit"]
            .iter()
            .any(|name| is_chart_node(*child, name))
    }) else {
        return BTreeMap::new();
    };
    let number_format = chart_number_format(cache);
    let mut points = BTreeMap::new();
    for point in cache.children().filter(|child| is_chart_node(*child, "pt")) {
        if points.len() >= MAX_CHART_POINTS {
            break;
        }
        let Some(index) = point
            .attribute("idx")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| *index < MAX_CHART_POINTS)
        else {
            continue;
        };
        let Some(value) = point
            .children()
            .find(|child| is_chart_node(*child, "v"))
            .and_then(|child| child.text())
        else {
            continue;
        };
        let value = if matches!(cache.tag_name().name(), "numCache" | "numLit") {
            format_numeric_value(value, number_format, date_1904)
        } else {
            value.to_owned()
        };
        let value = clean_label(&value, MAX_CHART_LABEL_CHARS);
        if !value.is_empty() {
            points.entry(index).or_insert(value);
        }
    }
    points
}

fn chart_number_format(cache: Node<'_, '_>) -> NumericFormat {
    if !is_chart_node(cache, "numCache") && !is_chart_node(cache, "numLit") {
        return NumericFormat::General;
    }
    let Some(code) = cache
        .children()
        .find(|child| is_chart_node(*child, "formatCode"))
        .and_then(|child| child.text())
        .filter(|code| code.len() <= MAX_CHART_FORMAT_CODE_BYTES)
    else {
        return NumericFormat::General;
    };
    classify_number_format(code)
}

fn chart_kind(node: Node<'_, '_>) -> Option<&'static str> {
    [
        ("barChart", "Bar chart"),
        ("lineChart", "Line chart"),
        ("areaChart", "Area chart"),
        ("pieChart", "Pie chart"),
        ("doughnutChart", "Doughnut chart"),
        ("scatterChart", "Scatter chart"),
        ("radarChart", "Radar chart"),
        ("stockChart", "Stock chart"),
        ("bubbleChart", "Bubble chart"),
    ]
    .into_iter()
    .find_map(|(element, label)| is_chart_node(node, element).then_some(label))
}

fn render_chart_row(output: &mut String, row: usize, charts: &[WorksheetChart]) -> Result<()> {
    push_bounded(output, "<tr><th scope=\"row\">Chart · row ")?;
    push_bounded(output, &row.to_string())?;
    push_bounded(output, "</th><td>")?;
    for (chart_index, chart) in charts.iter().enumerate() {
        if chart_index != 0 {
            push_bounded(output, "<br/><br/>")?;
        }
        if !chart.title.is_empty() {
            push_bounded(output, "<strong>")?;
            escape_into(output, &chart.title);
            push_bounded(output, "</strong> — ")?;
        }
        escape_into(output, &chart.kind);
        if chart.series.is_empty() {
            push_bounded(output, "<br/>No cached chart series are available.")?;
            continue;
        }
        for series in &chart.series {
            push_bounded(output, "<br/><strong>")?;
            escape_into(output, &series.name);
            push_bounded(output, "</strong>")?;
            if series.points.is_empty() {
                push_bounded(output, " — no cached values")?;
                continue;
            }
            for (category, value) in &series.points {
                push_bounded(output, "<br/>")?;
                escape_into(output, category);
                push_bounded(output, ": ")?;
                escape_into(output, value);
            }
        }
        if chart.truncated {
            push_bounded(
                output,
                "<br/><em>More chart values were omitted at the Reader limit.</em>",
            )?;
        }
    }
    push_bounded(output, "</td></tr>")?;
    ensure_output_limit(output)
}

fn read_binary_part<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
    path: &str,
    cap: usize,
) -> Result<Vec<u8>> {
    let index = *parts
        .get(path)
        .ok_or("The spreadsheet package is missing an image part")?;
    let mut entry = zip.by_index(index)?;
    if entry.size() > cap as u64 {
        return Err("A spreadsheet image exceeds its size limit".into());
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .by_ref()
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        return Err("A spreadsheet image expands beyond its size limit".into());
    }
    Ok(bytes)
}

fn raster_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

fn is_drawing_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((DRAWING_NS, local)) || node.has_tag_name((STRICT_DRAWING_NS, local))
}

fn is_chart_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((CHART_NS, local)) || node.has_tag_name((STRICT_CHART_NS, local))
}

fn is_sheet_drawing_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((SHEET_DRAWING_NS, local))
        || node.has_tag_name((STRICT_SHEET_DRAWING_NS, local))
}

fn internal_location(
    location: &str,
    current_sheet: usize,
    sheets: &HashMap<String, usize>,
) -> Option<CellLink> {
    let (sheet, reference) =
        location
            .rsplit_once('!')
            .map_or((None, location), |(sheet, reference)| {
                let sheet = sheet.trim_matches('\'').replace("''", "'");
                (Some(sheet), reference)
            });
    let reference = reference.trim_start_matches('$').replace('$', "");
    if !valid_cell_reference(&reference) {
        return None;
    }
    let index = match sheet {
        Some(name) => *sheets.get(&name.to_lowercase())?,
        None => current_sheet,
    };
    let reference = reference.to_ascii_uppercase();
    Some({
        let target = format!("s{index}-{reference}");
        CellLink::Internal(target)
    })
}

fn safe_external_link(url: &str) -> Option<String> {
    (url.len() <= 2048
        && !url.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && (url.starts_with("https://") || url.starts_with("http://")))
    .then(|| url.to_owned())
}

fn parse_ooxml_bool(value: &str) -> Result<bool> {
    match value {
        "0" | "false" | "FALSE" => Ok(false),
        "1" | "true" | "TRUE" => Ok(true),
        _ => Err("A SpreadsheetML boolean value is invalid".into()),
    }
}

fn content_types(xml: &str) -> Result<HashMap<String, String>> {
    let document = parse_xml(xml)?;
    if !document.root_element().has_tag_name((TYPES_NS, "Types")) {
        return Err("The spreadsheet content-types document has an unsupported namespace".into());
    }
    let mut types = HashMap::new();
    for node in document.root_element().children().filter(Node::is_element) {
        if !node.has_tag_name((TYPES_NS, "Override")) {
            continue;
        }
        let part = node
            .attribute("PartName")
            .ok_or("A package content type has no part name")?;
        let part = part
            .strip_prefix('/')
            .ok_or("A package part name is not absolute")?;
        if !is_archive_path(part) {
            return Err("The package contains an unsafe part name".into());
        }
        let kind = node
            .attribute("ContentType")
            .ok_or("A package part has no content type")?;
        if types.insert(part.to_owned(), kind.to_owned()).is_some() {
            return Err("The package declares a duplicate part content type".into());
        }
    }
    Ok(types)
}

fn relationships(xml: &str, source: &str) -> Result<BTreeMap<String, Relationship>> {
    let document = parse_xml(xml)?;
    if !document
        .root_element()
        .has_tag_name((RELS_NS, "Relationships"))
    {
        return Err("A package relationships part has an unsupported namespace".into());
    }
    let mut relations = BTreeMap::new();
    for node in document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((RELS_NS, "Relationship")))
    {
        let id = node
            .attribute("Id")
            .ok_or("A package relationship has no ID")?;
        let kind = node
            .attribute("Type")
            .ok_or("A package relationship has no type")?;
        let raw_target = node
            .attribute("Target")
            .ok_or("A package relationship has no target")?;
        let external = node.attribute("TargetMode") == Some("External");
        let target = if external {
            raw_target.to_owned()
        } else {
            resolve_target(source, raw_target)?
        };
        if relations
            .insert(
                id.to_owned(),
                Relationship {
                    kind: kind.to_owned(),
                    target,
                    external,
                },
            )
            .is_some()
        {
            return Err("A package relationships part contains duplicate IDs".into());
        }
    }
    Ok(relations)
}

fn resolve_target(source: &str, target: &str) -> Result<String> {
    if target.is_empty()
        || target
            .chars()
            .any(|ch| matches!(ch, '?' | '#' | '\\' | ':'))
        || target.chars().any(char::is_control)
    {
        return Err("A package relationship has an invalid internal target".into());
    }
    let mut path = if target.starts_with('/') {
        Vec::new()
    } else {
        source
            .rsplit_once('/')
            .map_or_else(Vec::new, |(parent, _)| {
                parent.split('/').map(str::to_owned).collect()
            })
    };
    for segment in target.trim_start_matches('/').split('/') {
        match segment {
            "" | "." => (),
            ".." if path.pop().is_some() => (),
            ".." => return Err("A package relationship escapes the package".into()),
            segment if segment.chars().any(char::is_control) => {
                return Err("A package relationship has an invalid path segment".into());
            }
            segment => path.push(segment.to_owned()),
        }
    }
    let path = path.join("/");
    if !is_archive_path(&path) {
        return Err("A package relationship has an unsafe internal target".into());
    }
    Ok(path)
}

fn core_properties<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
    relations: &BTreeMap<String, Relationship>,
) -> Result<(
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
)> {
    let Some(relation) = relations.values().find(|relation| {
        relation.kind.ends_with("/metadata/core-properties") && !relation.external
    }) else {
        return Ok((None, None, None, None, None));
    };
    if !parts.contains_key(&relation.target) {
        return Err("The core-properties relationship points to a missing part".into());
    }
    let xml = read_xml_part(zip, parts, &relation.target, MAX_PART_BYTES)?;
    let document = parse_xml(&xml)?;
    let root = document.root_element();
    let child = |namespace, name| {
        root.children()
            .find(|node| node.has_tag_name((namespace, name)))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| clean_label(value, 4096))
    };
    let title = child(DC_NS, "title");
    let author = child(DC_NS, "creator");
    let description = child(DC_NS, "description");
    let keywords = child(CORE_NS, "keywords");
    let language = child(DCTERMS_NS, "language");
    Ok((title, author, description, keywords, language))
}

fn read_xml_part<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    parts: &HashMap<String, usize>,
    path: &str,
    cap: usize,
) -> Result<String> {
    let index = *parts
        .get(path)
        .ok_or("The spreadsheet package is missing a required part")?;
    let mut entry = zip.by_index(index)?;
    if entry.size() > cap as u64 {
        return Err("A spreadsheet XML part exceeds its size limit".into());
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .by_ref()
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        return Err("A spreadsheet XML part expands beyond its size limit".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "A spreadsheet XML part is not UTF-8")?;
    Ok(text)
}

fn parse_xml(xml: &str) -> Result<Xml<'_>> {
    Ok(Xml::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: MAX_XML_NODES,
            ..ParsingOptions::default()
        },
    )?)
}

fn is_main_node(node: Node<'_, '_>, local: &str) -> bool {
    node.has_tag_name((MAIN_NS, local)) || node.has_tag_name((STRICT_MAIN_NS, local))
}

fn relationships_name(source: &str) -> String {
    source.rsplit_once('/').map_or_else(
        || format!("_rels/{source}.rels"),
        |(parent, filename)| format!("{parent}/_rels/{filename}.rels"),
    )
}

fn valid_cell_reference(reference: &str) -> bool {
    let mut letters = 0;
    let mut digits = 0;
    let mut numeric_column = 0_u32;
    let mut in_digits = false;
    for byte in reference.bytes() {
        if !in_digits && byte.is_ascii_alphabetic() && letters < 3 {
            letters += 1;
            numeric_column = numeric_column * 26 + u32::from(byte.to_ascii_uppercase() - b'A' + 1);
        } else if byte.is_ascii_digit() {
            in_digits = true;
            digits += 1;
        } else {
            return false;
        }
    }
    let row = reference.bytes().skip(letters).fold(0_u32, |value, digit| {
        value
            .saturating_mul(10)
            .saturating_add(u32::from(digit - b'0'))
    });
    letters > 0 && digits > 0 && numeric_column <= 16_384 && (1..=1_048_576).contains(&row)
}

fn column_name(mut column: usize) -> String {
    let mut output = Vec::new();
    while column > 0 {
        let remainder = (column - 1) % 26;
        output.push((b'A' + remainder as u8) as char);
        column = (column - 1) / 26;
    }
    output.iter().rev().collect()
}

fn clean_label(value: &str, max_bytes: usize) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .take(max_bytes)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn escape_into(output: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            _ => output.push(ch),
        }
    }
}

fn push_bounded(output: &mut String, text: &str) -> Result<()> {
    if output.len().saturating_add(text.len()) > MAX_OUTPUT_BYTES {
        return Err("The spreadsheet reading view exceeds its 8 MiB output limit".into());
    }
    output.push_str(text);
    Ok(())
}

fn ensure_output_limit(output: &str) -> Result<()> {
    if output.len() > MAX_OUTPUT_BYTES {
        Err("The spreadsheet reading view exceeds its 8 MiB output limit".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn workbook_fixture() -> Vec<u8> {
        let files = [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/diagrams/data1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rWorkbook" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><workbookPr date1904="true"/><sheets><sheet name="Reading" sheetId="1" r:id="rSheet"/><sheet name="Other Data" sheetId="2" r:id="rSheet2"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rSheet" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rSheet2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rStrings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
            ),
            (
                "xl/sharedStrings.xml",
                r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><r><t>Harbor</t></r><r><t> notes</t></r></si></sst>"#,
            ),
            (
                "xl/styles.xml",
                r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellStyleXfs count="1"><xf numFmtId="0"/></cellStyleXfs><cellXfs count="2"><xf xfId="0"/><xf xfId="0" numFmtId="14" applyNumberFormat="1"/></cellXfs></styleSheet>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><f>2+4</f><v>6</v></c><c r="C1" t="inlineStr"><is><t>Open &amp; read</t></is></c></row><row r="3"><c r="D3" t="b"><v>1</v></c></row></sheetData><hyperlinks><hyperlink ref="C1" r:id="rLink"/><hyperlink ref="D3" location="'Other Data'!$B$2"/></hyperlinks><drawing r:id="rDrawing"/></worksheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="2"><c r="B2" t="inlineStr"><is><t>Destination</t></is></c><c r="C2" s="1"><v>0</v></c></row><row r="4"><c r="B4" t="inlineStr"><is><t>Merged heading</t></is></c></row></sheetData><mergeCells count="1"><mergeCell ref="B4:C4"/></mergeCells></worksheet>"#,
            ),
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rLink" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/book" TargetMode="External"/><Relationship Id="rDrawing" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#,
            ),
            (
                "xl/drawings/drawing1.xml",
                r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"><xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="1" name="Harbor" descr="Harbor chart"/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rImage"/></xdr:blipFill></xdr:pic></xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="Review note" descr="Process note"/></xdr:nvSpPr><xdr:spPr/><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Review the</a:t></a:r><a:r><a:t xml:space="preserve"> route</a:t></a:r></a:p></xdr:txBody></xdr:sp></xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="4" name="Project flow"/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds r:dm="rDiagram"/></a:graphicData></a:graphic></xdr:graphicFrame></xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Monthly sales"/></xdr:nvGraphicFramePr><xdr:xfrm/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rChart"/></a:graphicData></a:graphic></xdr:graphicFrame></xdr:twoCellAnchor></xdr:wsDr>"#,
            ),
            (
                "xl/drawings/_rels/drawing1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rImage" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/><Relationship Id="rChart" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/><Relationship Id="rDiagram" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData" Target="../diagrams/data1.xml"/></Relationships>"#,
            ),
            (
                "xl/diagrams/data1.xml",
                r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="0" type="doc"/><dgm:pt modelId="1"><dgm:t><a:p><a:r><a:t>Plan</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="2"><dgm:t><a:p><a:r><a:t>Read</a:t></a:r><a:r><a:t xml:space="preserve"> real docs</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="3" type="parOf" srcId="0" destId="1" srcOrd="0" destOrd="0"/><dgm:cxn modelId="4" type="parOf" srcId="1" destId="2" srcOrd="0" destOrd="0"/></dgm:cxnLst></dgm:dataModel>"#,
            ),
            (
                "xl/charts/chart1.xml",
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Monthly sales</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:barChart><c:ser><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Jan</c:v></c:pt><c:pt idx="1"><c:v>Feb</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>20</c:v></c:pt><c:pt idx="1"><c:v>35</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#,
            ),
        ];
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in files {
            writer
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        writer
            .start_file(
                "xl/media/image1.png",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer
            .write_all(&[
                0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78,
                0x9c, 0x63, 0xf8, 0x0f, 0x04, 0x00, 0x09, 0xfb, 0x03, 0xfd, 0xfb, 0x5e, 0x6b, 0x2b,
                0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
            ])
            .unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn worksheet_picture_alt_prefers_description_then_bounded_title() {
        let described = Xml::parse(
            r#"<xdr:pic xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:nvPicPr><xdr:cNvPr id="1" name="Harbor" descr="Harbor chart" title="Harbor image"/></xdr:nvPicPr></xdr:pic>"#,
        )
        .unwrap();
        assert_eq!(picture_alt(described.root_element()), "Harbor chart");

        let titled = Xml::parse(
            r#"<xdr:pic xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:nvPicPr><xdr:cNvPr id="1" name="Harbor" title="Harbor image"/></xdr:nvPicPr></xdr:pic>"#,
        )
        .unwrap();
        assert_eq!(picture_alt(titled.root_element()), "Harbor image");

        let long_title = "航".repeat(MAX_IMAGE_DESCRIPTION_CHARS + 1);
        let long = format!(
            r#"<xdr:pic xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:nvPicPr><xdr:cNvPr id="1" name="Harbor" title="{long_title}"/></xdr:nvPicPr></xdr:pic>"#,
        );
        let long = Xml::parse(&long).unwrap();
        assert_eq!(
            picture_alt(long.root_element()).chars().count(),
            MAX_IMAGE_DESCRIPTION_CHARS
        );

        let unnamed = Xml::parse(
            r#"<xdr:pic xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:nvPicPr><xdr:cNvPr id="1" name="Harbor"/></xdr:nvPicPr></xdr:pic>"#,
        )
        .unwrap();
        assert_eq!(picture_alt(unnamed.root_element()), "Worksheet image");
    }

    #[test]
    #[ignore = "Frozen format: the 2026-12-14 direction reset (docs/plan.md) stops work on PowerPoint, XPS, Excel, Word, ODT, RTF and CHM. The code stays until a removal decision."]
    fn opens_workbook_in_sheet_order_and_keeps_cell_addresses_values_and_safe_links() {
        let bytes = workbook_fixture();
        let len = bytes.len() as u64;
        let document = open(Cursor::new(bytes), len, "fallback").unwrap();
        assert_eq!(document.title, "fallback");
        assert_eq!(document.toc.len(), 2);
        assert_eq!(document.toc[0].label, "Reading");
        assert_eq!(document.toc[1].label, "Other Data");
        assert!(document.xhtml.contains("Harbor notes"));
        assert!(document.xhtml.contains("B1:</strong> 6"));
        assert!(document.xhtml.contains("Formula: =2+4"));
        assert!(
            document
                .xhtml
                .contains("C1:</strong> <a href=\"https://example.org/book\">")
        );
        assert!(
            document
                .xhtml
                .contains("D3:</strong> <a href=\"#s1-B2\">TRUE</a>")
        );
        assert!(document.xhtml.contains("B2:</strong> Destination"));
        assert!(document.xhtml.contains("C2:</strong> 1904-01-01"));
        assert!(document.xhtml.contains("B4:C4:</strong> Merged heading"));
        assert!(
            document
                .xhtml
                .contains("<img src=\"xlsx-images/image-1.png\" alt=\"Harbor chart\"/>")
        );
        assert!(
            document
                .xhtml
                .contains("<strong>Monthly sales</strong> — Bar chart")
        );
        assert!(
            document
                .xhtml
                .contains("<strong>Revenue</strong><br/>Jan: 20<br/>Feb: 35")
        );
        assert!(document.xhtml.contains("Drawing · row 1"));
        assert!(
            document
                .xhtml
                .contains("<strong>C:</strong> Process note: Review the route")
        );
        assert!(document.xhtml.contains("Drawing · row 3"));
        assert!(document.xhtml.contains(
            "<strong>D:</strong> &emsp;SmartArt: Plan<br/><strong>D:</strong> &emsp;&emsp;SmartArt: Read real docs"
        ));
        assert!(document.resources.contains_key("xlsx-images/image-1.png"));
    }

    #[test]
    fn chart_summary_reads_only_bounded_cached_series_values() {
        let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Quarterly &amp; annual</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:lineChart><c:ser><c:tx><c:v>Read hours</c:v></c:tx><c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Q1</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$1:$B$2</c:f><c:numCache><c:formatCode>0.0%</c:formatCode><c:pt idx="0"><c:v>0.125</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:lineChart></c:plotArea></c:chart></c:chartSpace>"#;
        let mut point_count = 0;
        let chart = chart_summary(xml, &mut point_count, false)
            .unwrap()
            .unwrap();
        assert_eq!(chart.title, "Quarterly & annual");
        assert_eq!(chart.kind, "Line chart");
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].name, "Read hours");
        assert_eq!(
            chart.series[0].points,
            [("Q1".to_owned(), "12.5%".to_owned())]
        );
        assert_eq!(point_count, 1);
    }

    #[test]
    fn chart_summary_formats_numeric_categories_with_the_workbook_date_epoch() {
        let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:ser><c:cat><c:numRef><c:numCache><c:formatCode>yyyy-mm-dd</c:formatCode><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:cat><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>3</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let mut point_count = 0;
        let chart = chart_summary(xml, &mut point_count, true).unwrap().unwrap();

        assert_eq!(
            chart.series[0].points,
            [("1904-01-02".to_owned(), "3".to_owned())]
        );
        assert_eq!(point_count, 1);
    }

    #[test]
    fn resolves_package_relationships_without_leaving_the_zip_root() {
        assert_eq!(
            resolve_target("xl/workbook.xml", "worksheets/sheet1.xml").unwrap(),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve_target("xl/workbook.xml", "/xl/sharedStrings.xml").unwrap(),
            "xl/sharedStrings.xml"
        );
        assert!(resolve_target("xl/workbook.xml", "../../../outside.xml").is_err());
        assert!(resolve_target("xl/workbook.xml", "https://example.org/file").is_err());
    }

    #[test]
    fn accepts_only_bounded_excel_cell_references() {
        for reference in ["A1", "XFD1048576", "aa27"] {
            assert!(valid_cell_reference(reference));
        }
        for reference in ["A0", "XFE1", "A1048577", "A1:B2", "../A1"] {
            assert!(!valid_cell_reference(reference));
        }
    }

    #[test]
    fn applies_bounded_number_formats_with_style_inheritance_and_excel_epochs() {
        let styles = parse_cell_formats(
            r##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="6"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/><numFmt numFmtId="165" formatCode="0.00%"/><numFmt numFmtId="166" formatCode="#,##0.00"/><numFmt numFmtId="167" formatCode="mm:ss"/><numFmt numFmtId="168" formatCode="m/d/yy h:mm AM/PM"/><numFmt numFmtId="169" formatCode="0.00;[Red](0.00)"/></numFmts><cellStyleXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellStyleXfs><cellXfs count="12"><xf xfId="0"/><xf xfId="0" numFmtId="14" applyNumberFormat="1"/><xf xfId="0" numFmtId="164" applyNumberFormat="1"/><xf xfId="0" numFmtId="165" applyNumberFormat="1"/><xf xfId="0" numFmtId="166" applyNumberFormat="1"/><xf xfId="0" numFmtId="46" applyNumberFormat="1"/><xf xfId="0" numFmtId="22" applyNumberFormat="1"/><xf xfId="1" numFmtId="0" applyNumberFormat="0"/><xf xfId="0" numFmtId="167" applyNumberFormat="1"/><xf xfId="0" numFmtId="168" applyNumberFormat="1"/><xf xfId="0" numFmtId="169" applyNumberFormat="1"/><xf xfId="0" numFmtId="37" applyNumberFormat="1"/></cellXfs></styleSheet>"##,
        )
        .unwrap();
        let formatted = |cell: &str, date_1904| {
            let xml = format!(r#"<worksheet xmlns="{MAIN_NS}">{cell}</worksheet>"#);
            let document = parse_xml(&xml).unwrap();
            cell_value(
                document.root_element().first_element_child().unwrap(),
                &[],
                &styles,
                date_1904,
            )
            .unwrap()
            .text
        };

        assert_eq!(formatted(r#"<c s="1"><v>60</v></c>"#, false), "1900-02-29");
        assert_eq!(formatted(r#"<c s="1"><v>61</v></c>"#, false), "1900-03-01");
        assert_eq!(formatted(r#"<c s="1"><v>0</v></c>"#, true), "1904-01-01");
        assert_eq!(formatted(r#"<c s="2"><v>1</v></c>"#, false), "1900-01-01");
        assert_eq!(formatted(r#"<c s="3"><v>0.125</v></c>"#, false), "12.50%");
        assert_eq!(
            formatted(r#"<c s="4"><v>1234.5</v></c>"#, false),
            "1,234.50"
        );
        assert_eq!(formatted(r#"<c s="5"><v>1.5</v></c>"#, false), "36:00:00");
        assert_eq!(
            formatted(r#"<c s="6"><v>1.5</v></c>"#, false),
            "1900-01-01 12:00"
        );
        assert_eq!(formatted(r#"<c s="7"><v>1</v></c>"#, false), "1900-01-01");
        assert_eq!(formatted(r#"<c s="8"><v>0.5</v></c>"#, false), "00:00");
        assert_eq!(
            formatted(r#"<c s="9"><v>2.5</v></c>"#, false),
            "1900-01-02 12:00 PM"
        );
        assert_eq!(formatted(r#"<c s="10"><v>-12.3</v></c>"#, false), "(12.30)");
        assert_eq!(formatted(r#"<c s="11"><v>-1234</v></c>"#, false), "(1,234)");
        assert_eq!(excel_date(1.999_999_999_9, false), Some((1900, 1, 2, 0)));
    }

    #[test]
    fn rejects_bad_style_inheritance_and_reserved_custom_number_format_ids() {
        let missing_base = parse_cell_formats(
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellStyleXfs><xf numFmtId="0"/></cellStyleXfs><cellXfs><xf xfId="2"/></cellXfs></styleSheet>"#,
        );
        assert!(missing_base.is_err());

        let reserved_id = parse_cell_formats(
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts><numFmt numFmtId="14" formatCode="yyyy-mm-dd"/></numFmts></styleSheet>"#,
        );
        assert!(reserved_id.is_err());
    }

    #[test]
    fn retains_the_merged_range_on_its_top_left_reading_cell() {
        let sheet = parse_xml(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><mergeCells count="1"><mergeCell ref="A1:C2"/></mergeCells></worksheet>"#,
        )
        .unwrap();
        let merged = merged_ranges(&sheet).unwrap();
        assert_eq!(merged.get("A1").map(String::as_str), Some("A1:C2"));

        let reversed = parse_xml(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><mergeCells><mergeCell ref="C2:A1"/></mergeCells></worksheet>"#,
        )
        .unwrap();
        assert!(merged_ranges(&reversed).is_err());

        let overlapping = parse_xml(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><mergeCells><mergeCell ref="A1:C2"/><mergeCell ref="C2:D4"/></mergeCells></worksheet>"#,
        )
        .unwrap();
        assert!(merged_ranges(&overlapping).is_err());
    }
}
