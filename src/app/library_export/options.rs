//! KOReader's exporter options (`plugins/exporter.koplugin`): the Markdown
//! layout with style formatting and backlinks (`template/md.lua`), the JSON
//! book checksum (`target/json.lua`), and several formats in one run.
use super::{Document, Format};
use crate::highlight_style::HighlightStyle;
use serde::{Deserialize, Serialize};

/// KOReader's Markdown formatters (`template/md.lua` `formatters`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::app) enum Formatter {
    None,
    Bold,
    Highlight,
    #[default]
    Italic,
    BoldItalic,
    UnderlineMarkdownit,
    UnderlineUTag,
    Strikethrough,
}

impl Formatter {
    const ALL: [Self; 8] = [
        Self::None,
        Self::Bold,
        Self::Highlight,
        Self::Italic,
        Self::BoldItalic,
        Self::UnderlineMarkdownit,
        Self::UnderlineUTag,
        Self::Strikethrough,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Bold => "Bold",
            Self::Highlight => "Highlight",
            Self::Italic => "Italic",
            Self::BoldItalic => "Bold italic",
            Self::UnderlineMarkdownit => "Underline (++)",
            Self::UnderlineUTag => "Underline (<u> tags)",
            Self::Strikethrough => "Strikethrough",
        }
    }

    fn wrap(self, text: &str) -> String {
        match self {
            Self::None => text.to_owned(),
            Self::Bold => format!("**{text}**"),
            Self::Highlight => format!("=={text}=="),
            Self::Italic => format!("*{text}*"),
            Self::BoldItalic => format!("**_{text}_**"),
            Self::UnderlineMarkdownit => format!("++{text}++"),
            Self::UnderlineUTag => format!("<u>{text}</u>"),
            Self::Strikethrough => format!("~~{text}~~"),
        }
    }

    pub(super) fn next(self) -> Self {
        let index = Self::ALL.iter().position(|item| *item == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

fn style_index(style: HighlightStyle) -> usize {
    HighlightStyle::ALL
        .iter()
        .position(|item| *item == style)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app) struct Options {
    /// "Format highlights based on style".
    pub(super) style_formatting: bool,
    /// "Export backlinks": a link to the book file under each highlight.
    pub(super) backlinks: bool,
    /// One formatter per highlight style, in `HighlightStyle::ALL` order.
    pub(super) formatters: [Formatter; 4],
    /// The JSON exporter's book checksum (`md5sum`).
    pub(super) json_md5: bool,
    /// The formats "Export in chosen formats" writes.
    pub(super) formats: Vec<Format>,
}

impl Default for Options {
    fn default() -> Self {
        // KOReader's defaults: lighten italic, underscore ++, strikeout ~~, invert bold.
        let mut formatters = [Formatter::Italic; 4];
        formatters[style_index(HighlightStyle::Underline)] = Formatter::UnderlineMarkdownit;
        formatters[style_index(HighlightStyle::Strikethrough)] = Formatter::Strikethrough;
        formatters[style_index(HighlightStyle::Invert)] = Formatter::Bold;
        Self {
            style_formatting: true,
            backlinks: false,
            formatters,
            json_md5: false,
            formats: vec![Format::Markdown],
        }
    }
}

impl Options {
    pub(super) fn formatter(&self, style: HighlightStyle) -> Formatter {
        self.formatters[style_index(style)]
    }

    pub(super) fn cycle_formatter(&mut self, style: HighlightStyle) {
        let slot = &mut self.formatters[style_index(style)];
        *slot = slot.next();
    }

    pub(super) fn toggle_format(&mut self, format: Format) {
        if let Some(index) = self.formats.iter().position(|item| *item == format) {
            self.formats.remove(index);
        } else {
            self.formats.push(format);
        }
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// KOReader's `os.date("%d %B %Y %I:%M:%S %p")`.
fn markdown_date(seconds: i64) -> Option<String> {
    let local = crate::mark_time::local_parts(seconds)?;
    let month = MONTHS.get(usize::try_from(local.month).ok()?.checked_sub(1)?)?;
    let hour = match local.hour % 12 {
        0 => 12,
        hour => hour,
    };
    let period = if local.hour < 12 { "AM" } else { "PM" };
    Some(format!(
        "{:02} {month} {:04} {hour:02}:{:02}:{:02} {period}",
        local.day, local.year, local.minute, local.second
    ))
}

/// KOReader's Markdown layout: `# title`, `##### author`, `## chapter` when
/// it changes, `### Page N @ date`, the text formatted by its style, the note
/// after `---`, and an optional backlink.
pub(super) fn markdown(documents: &[Document], options: &Options) -> String {
    let mut books = Vec::new();
    for document in documents {
        let mut lines = vec![format!("# {}", document.title)];
        let author = document.author.as_deref().unwrap_or("N/A");
        lines.push(format!("##### {}\n", author.replace('\n', ", ")));
        let mut chapter: Option<&str> = None;
        for entry in &document.entries {
            if let Some(current) = entry.chapter.as_deref()
                && chapter != Some(current)
            {
                chapter = Some(current);
                lines.push(format!("## {current}"));
            }
            let page = entry.page.as_ref().map(|value| {
                value
                    .as_str()
                    .map_or_else(|| format!("Page {value}"), str::to_owned)
            });
            let date = entry.time.and_then(markdown_date);
            let heading = match (entry.sort, page, date) {
                ("bookmark", page, date) => {
                    let mut parts = vec!["Bookmark".to_owned()];
                    parts.extend(page);
                    let mut heading = parts.join(" · ");
                    if let Some(date) = date {
                        heading = format!("{heading} @ {date}");
                    }
                    heading
                }
                (_, Some(page), Some(date)) => format!("{page} @ {date}"),
                (_, Some(page), None) => page,
                (_, None, Some(date)) => date,
                (_, None, None) => "Highlight".to_owned(),
            };
            lines.push(format!("### {heading}"));
            match entry.drawer {
                Some(style) if options.style_formatting && entry.sort != "bookmark" => {
                    lines.push(options.formatter(style).wrap(&entry.text));
                }
                _ => lines.push(entry.text.clone()),
            }
            if let Some(note) = &entry.note {
                lines.push(format!("\n---\n{note}"));
            }
            if options.backlinks
                && let Some(file) = &document.file
            {
                lines.push(format!("\n[View in book](<file://{}>)", file.display()));
            }
        }
        books.push(lines.join("\n"));
    }
    let mut output = books.join("\n\n");
    output.push('\n');
    output
}

/// The JSON exporter's `md5sum` of the whole book file.
pub(super) fn file_md5(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut context = md5::Context::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        context.consume(&buffer[..read]);
    }
    Some(format!("{:x}", context.finalize()))
}
