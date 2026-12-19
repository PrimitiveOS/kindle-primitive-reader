//! Native subsets of KOReader's selectable User-Agent stylesheets.
//!
//! These rules are authored for PrimitiveOS's supported cascade instead of
//! bundling KOReader's GPL stylesheet assets. Unsupported CSS properties remain
//! covered by the documented renderer limits.

use crate::BaseStylesheet;

pub(super) fn css(stylesheet: BaseStylesheet) -> &'static str {
    match stylesheet {
        BaseStylesheet::Auto | BaseStylesheet::None => "",
        BaseStylesheet::Traditional => TRADITIONAL,
        BaseStylesheet::HtmlStandard => HTML_STANDARD,
        BaseStylesheet::FictionBook => FICTIONBOOK,
        BaseStylesheet::LegacyChm => LEGACY_CHM,
        BaseStylesheet::LegacyCr3 => LEGACY_CR3,
        BaseStylesheet::LegacyDoc => LEGACY_DOC,
        BaseStylesheet::LegacyDictionary => LEGACY_DICTIONARY,
        BaseStylesheet::LegacyHtml => LEGACY_HTML,
        BaseStylesheet::LegacyRtf => LEGACY_RTF,
        BaseStylesheet::LegacyTxt => LEGACY_TXT,
    }
}

/// Shared reading rules for KOReader's classic-format compatibility styles.
/// The pinned CHM/DOC and HTML/RTF/TXT sheets share the same prose and heading
/// model; keep dictionary rendering separate because its title and spacing
/// rules are intentionally different.
pub(super) fn legacy_classic_rules(stylesheet: BaseStylesheet) -> &'static str {
    match stylesheet {
        BaseStylesheet::LegacyChm
        | BaseStylesheet::LegacyDoc
        | BaseStylesheet::LegacyHtml
        | BaseStylesheet::LegacyRtf
        | BaseStylesheet::LegacyTxt => LEGACY_CLASSIC,
        BaseStylesheet::LegacyCr3 => "",
        _ => "",
    }
}

/// Compact pronunciation text, authored as a native UA default. Reader paints
/// standard ruby in a separate annotation pass and applies this same style when
/// `ruby_inline` moves the text into the surrounding paragraph flow.
pub(super) fn ruby_defaults() -> &'static str {
    "rt {font-size:42%;line-height:1.6;}"
}

/// CRE retains hidden table structure in its grid, then treats `visibility:
/// collapse` like hidden paint. Keep these UA defaults active even when the
/// optional prose stylesheet is set to None.
pub(super) fn hidden_table_defaults() -> &'static str {
    r#"
    colgroup[hidden] { display:table-column-group; visibility:collapse; }
    col[hidden] { display:table-column; visibility:collapse; }
    thead[hidden] { display:table-header-group; visibility:collapse; }
    tbody[hidden] { display:table-row-group; visibility:collapse; }
    tfoot[hidden] { display:table-footer-group; visibility:collapse; }
    tr[hidden] { display:table-row; visibility:collapse; }
    th[hidden], td[hidden] { display:table-cell; visibility:collapse; }
    "#
}

pub(super) fn traditional_tables(stylesheet: BaseStylesheet) -> &'static str {
    if stylesheet != BaseStylesheet::Traditional {
        return "";
    }
    "
    table { font-size:80%; margin-top:3px; margin-bottom:3px; border-spacing:1px; }
    table table { font-size:100%; }
    td, th { padding:3px; }
    th { background-color:#ddd; font-weight:bold; text-align:center; }
    table caption { padding:4px; background-color:#eee; text-align:center; }
    thead, tbody, tfoot, table > tr { vertical-align:middle; }
    "
}

// Reader-authored subset of KOReader's epub.css: justified prose, indented
// paragraphs, book-like heading scales, and direction-aware block margins.
const TRADITIONAL: &str = r#"
span[type=pagebreak] { display: none; }
body { text-align: justify; }
h1, h2, h3, h4, h5, h6 { hyphens: none; margin-top: 0.7em; margin-bottom: 0.5em; }
h1 { font-size: 150%; }
h2 { font-size: 140%; }
h3 { font-size: 130%; }
h4 { font-size: 120%; }
h5 { font-size: 110%; }
h6 { font-size: 100%; }
:where(article, aside, nav, section) h1 { font-size: 140%; }
:where(article, aside, nav, section) :where(article, aside, nav, section) h1 { font-size: 130%; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1 { font-size: 120%; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1 { font-size: 110%; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1 { font-size: 100%; }
p { text-indent: 1.2em; margin-top: 0; margin-bottom: 0; }
blockquote { margin: 0.5em 1em 0.5em 2em; }
blockquote:dir(rtl) { margin-left: 1em; margin-right: 2em; }
ol, ul { margin: 0; margin-left: 1em; }
ol:dir(rtl), ul:dir(rtl) { margin-left: 0; margin-right: 1em; }
dl { margin-left: 0; }
dt { font-weight: bold; margin-top: 0.3em; margin-left: 0; }
dd { margin-left: 1.3em; }
dd:dir(rtl) { margin-left: 0; margin-right: 1.3em; }
a[href] { color: navy; }
pre, listing, plaintext, xmp, samp, tt, kbd, code { font-family: monospace; }
pre, xmp { text-align: left; margin-top: 0.5em; margin-bottom: 0.5em; }
hr { color: gray; border-style: solid; border-width: 1px; margin: 0.5em auto; }
q::before { content: open-quote; }
q::after { content: close-quote; }
big { font-size: larger; }
small { font-size: smaller; }
address, cite, dfn, var { font-style: italic; }
abbr[title], acronym[title] { text-decoration: underline; }
center { text-align: center; }
p[align=left i], div[align=left i], h1[align=left i], h2[align=left i], h3[align=left i], h4[align=left i], h5[align=left i], h6[align=left i] { text-align: left; }
p[align=right i], div[align=right i], h1[align=right i], h2[align=right i], h3[align=right i], h4[align=right i], h5[align=right i], h6[align=right i] { text-align: right; }
p[align=center i], div[align=center i], h1[align=center i], h2[align=center i], h3[align=center i], h4[align=center i], h5[align=center i], h6[align=center i], div[align=middle i] { text-align: center; }
p[align=justify i], div[align=justify i], h1[align=justify i], h2[align=justify i], h3[align=justify i], h4[align=justify i], h5[align=justify i], h6[align=justify i] { text-align: justify; }
"#;

// Both sheets hide EPUB 3 page-number markers, as KOReader's html5.css does
// (epub.css imports it); some carry the printed page number as text.
// Reader-authored HTML Standard defaults for long-form reading. Margins retain
// the pinned stylesheet semantics and follow the user's publisher-margin mode.
const HTML_STANDARD: &str = r#"
span[type=pagebreak] { display: none; }
h1 { font-size: 200%; margin-top: 0.67em; margin-bottom: 0.67em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
:where(article, aside, nav, section) h1, h2 { font-size: 150%; margin-top: 0.83em; margin-bottom: 0.83em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
:where(article, aside, nav, section) :where(article, aside, nav, section) h1, h3 { font-size: 117%; margin-top: 1em; margin-bottom: 1em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1, h4 { font-size: 100%; margin-top: 1.33em; margin-bottom: 1.33em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1, h5 { font-size: 83%; margin-top: 1.67em; margin-bottom: 1.67em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
:where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) :where(article, aside, nav, section) h1, h6 { font-size: 67%; margin-top: 2.33em; margin-bottom: 2.33em; font-weight: bold; page-break-inside: avoid; page-break-after: avoid; }
p { margin-top: 1em; margin-bottom: 1em; }
blockquote, figure { margin: 1em 40px; }
address { font-style: italic; }
dl { margin-top: 1em; margin-bottom: 1em; }
ol, ul { margin-top: 1em; margin-bottom: 1em; }
ol ol, ol ul, ol dl, ul ol, ul ul, ul dl, dl ol, dl ul, dl dl { margin-top: 0; margin-bottom: 0; }
dd { margin-left: 40px; }
dd:dir(rtl) { margin-left: 0; margin-right: 40px; }
pre, listing, plaintext, xmp { font-family: monospace; white-space: pre; padding-top: 1em; padding-bottom: 1em; }
pre[wrap] { white-space: pre-wrap; }
textarea { white-space: pre-wrap; }
samp, tt, kbd, code { font-family: monospace; }
a[href] { color: #00E; text-decoration: underline; }
hr { color: gray; border-style: inset; border-width: 1px; margin: 0.5em auto; }
q::before { content: open-quote; }
q::after { content: close-quote; }
big { font-size: larger; }
small { font-size: smaller; }
address, cite, dfn, var { font-style: italic; }
abbr[title], acronym[title] { text-decoration: underline; }
center { text-align: center; }
p[align=left i], div[align=left i], h1[align=left i], h2[align=left i], h3[align=left i], h4[align=left i], h5[align=left i], h6[align=left i] { text-align: left; }
p[align=right i], div[align=right i], h1[align=right i], h2[align=right i], h3[align=right i], h4[align=right i], h5[align=right i], h6[align=right i] { text-align: right; }
p[align=center i], div[align=center i], h1[align=center i], h2[align=center i], h3[align=center i], h4[align=center i], h5[align=center i], h6[align=center i], div[align=middle i] { text-align: center; }
p[align=justify i], div[align=justify i], h1[align=justify i], h2[align=justify i], h3[align=justify i], h4[align=justify i], h5[align=justify i], h6[align=justify i] { text-align: justify; }
"#;

// FictionBook content is normalized to XHTML at import. The preserved class
// names retain the distinctions that KOReader's fb2.css uses for verse, poems,
// epigraphs, citations, annotations, dates, and text authors.
const FICTIONBOOK: &str = r#"
body { text-align: left; text-indent: 0; page-break-after: always; }
p { text-align: justify; text-indent: 1.2em; }
hr { height: 1px; background-color: #808080; margin: 0.5em auto; }
li { text-indent: 0; }
li { display: list-item; }
ol { display: block; list-style-type: decimal; margin-left: 1em; }
ul { display: block; list-style-type: disc; margin-left: 1em; }
dl { margin-left: 0; }
dt { display: block; margin-left: 0; margin-top: 0.3em; font-weight: bold; }
dd { display: block; margin-left: 1.3em; }
h1.fb2-title, h2.fb2-title, h3.fb2-title, h4.fb2-title, h5.fb2-title, h6.fb2-title { font-size: 110%; margin-top: 0.7em; margin-bottom: 0.5em; page-break-before: always; page-break-inside: avoid; page-break-after: avoid; }
aside h1.fb2-title, aside h2.fb2-title, aside h3.fb2-title, aside h4.fb2-title, aside h5.fb2-title, aside h6.fb2-title { font-size: 100%; text-align: start; page-break-before: auto; page-break-inside: auto; page-break-after: auto; }
h1 p, h2 p, h3 p, h4 p, h5 p, h6 p { text-align: center; text-indent: 0; }
h1, h2, h3, h4, h5, h6 { text-align: center; text-indent: 0; font-weight: bold; hyphens: none; }
h1, h2 { page-break-before: always; page-break-inside: avoid; page-break-after: avoid; }
h3, h4, h5, h6 { page-break-inside: avoid; page-break-after: avoid; }
h3 { font-style: italic; }
blockquote.fb2-epigraph { text-align: left; text-indent: 1em; font-style: italic; padding: 0 1em 0 15%; margin-top: 15px; margin-bottom: 25px; }
blockquote.fb2-epigraph p, blockquote.fb2-cite p { text-align: left; text-indent: 0; }
blockquote.fb2-cite { text-align: justify; font-style: italic; padding-left: 5%; padding-right: 5%; margin-top: 20px; margin-bottom: 20px; }
div.fb2-poem { text-indent: 0; margin-top: 1em; margin-bottom: 1em; }
div.fb2-stanza { text-align: left; font-style: italic; padding-left: 15%; }
div.fb2-stanza + div.fb2-stanza { margin-top: 1em; }
p.fb2-verse { text-align: left; text-indent: 1em hanging; hyphens: none; }
p.fb2-text-author { font-weight: bold; font-style: italic; text-indent: 0; padding-left: 5%; }
p.fb2-date { font-style: italic; text-indent: 0; padding-left: 5%; }
div.fb2-annotation { font-size: 80%; font-style: italic; text-align: justify; text-indent: 1em; padding-left: 5%; padding-right: 5%; }
h3.fb2-subtitle { font-size: 100%; font-style: italic; text-align: center; text-indent: 0; font-weight: bold; hyphens: none; margin-top: 0.3em; margin-bottom: 0.3em; page-break-inside: avoid; page-break-after: avoid; }
table { font-size: 80%; width: 100%; border-collapse: collapse; }
table table { font-size: 100%; }
td, th { text-indent: 0; padding: 3px; }
th { font-weight: bold; text-align: center; background-color: #ddd; }
table caption { text-indent: 0; padding: 4px; background-color: #eee; }
table, th, td { border-width: 1px; border-style: solid; border-color: black; border-collapse: collapse; }
.fb2-spacing { letter-spacing: 5px; }
a.fb2-note { vertical-align: super; font-size: 70%; text-decoration: none; }
a.fb2-note::before { content: "\2060"; }
figure.fb3-cover, div.fb2-cover { margin: 0; text-align: center; text-indent: 0; page-break-after: always; }
div.fb2-cover figure { margin: 0; }
figure.fb3-cover img, div.fb2-cover img { width: 100%; }
code, pre { white-space: pre; text-align: left; font-family: monospace; }
tt, samp, kbd { font-family: monospace; }
strong, b { font-weight: bold; }
em, dfn, var { font-style: italic; }
u { text-decoration: underline; }
s { text-decoration: line-through; }
sub { vertical-align: sub; font-size: 70%; }
sup { vertical-align: super; font-size: 70%; }
small { font-size: 80%; }
big { font-size: 130%; }
nobr { display: inline; hyphens: none; white-space: nowrap; }
q::before { content: open-quote; }
q::after { content: close-quote; }
"#;

// Reader-authored compatibility sheets for old KOReader `css` sidecar values.
// They reproduce the broad reading intent of each retired sheet without
// bundling or translating KOReader's GPL stylesheet assets.
const LEGACY_CHM: &str = r#"
body { text-align: left; }
p { text-indent: 1em; padding-bottom: 0.35em; }
h1, h2, h3 { text-align: center; font-weight: bold; }
blockquote { padding-left: 1em; }
"#;

const LEGACY_CR3: &str = r#"
body { text-align: left; text-indent: 0; margin: 0; }
p { text-align: justify; text-indent: 2em; margin-top: 0; margin-bottom: 0; }
title p, subtitle p, h1 p, h2 p, h3 p, h4 p, h5 p, h6 p { text-align: center; text-indent: 0; }
title, h1, h2 { text-align: center; text-indent: 0; font-weight: bold; font-style: normal; hyphens: none; page-break-before: always; page-break-inside: avoid; page-break-after: avoid; }
title { display: block; font-size: 110%; margin-top: 0.7em; margin-bottom: 0.5em; }
subtitle, h3, h4, h5, h6 { display: block; text-align: center; text-indent: 0; font-weight: bold; font-style: normal; hyphens: none; page-break-inside: avoid; page-break-after: avoid; }
subtitle { font-style: italic; margin-top: 0.3em; margin-bottom: 0.3em; }
h1 { font-size: 150%; }
h2 { font-size: 140%; }
h3 { font-size: 130%; }
h4 { font-size: 120%; }
h5 { font-size: 110%; }
h6 { font-size: 100%; }
pre { display: block; white-space: pre; font-family: monospace; text-align: left; }
code { display: inline; white-space: pre; font-family: monospace; text-align: left; }
stanza { display: block; padding-left: 30%; text-align: left; font-style: italic; }
stanza + stanza { margin-top: 1em; }
poem { display: block; text-indent: 0; margin-top: 1em; margin-bottom: 1em; }
epigraph p, cite p { text-align: left; text-indent: 0; }
epigraph { display: block; padding-left: 25%; text-align: left; text-indent: 1px; font-style: italic; margin-top: 15px; margin-bottom: 25px; }
cite { display: block; font-style: italic; padding-left: 5%; padding-right: 5%; text-align: justify; margin-top: 20px; margin-bottom: 20px; }
v { display: block; text-align: left; text-indent: 0; hyphens: none; }
text-author { display: block; font-weight: bold; font-style: italic; padding-left: 5%; }
date { display: block; font-size: 80%; font-style: italic; text-align: center; }
annotation { display: block; padding-left: 5%; padding-right: 5%; font-size: 80%; font-style: italic; text-align: justify; text-indent: 2em; }
body[name="notes"] { font-size: 70%; }
aside section h1.fb2-title, aside section h2.fb2-title, aside section h3.fb2-title, aside section h4.fb2-title, aside section h5.fb2-title, aside section h6.fb2-title { display: run-in; text-align: start; font-size: 110%; font-weight: bold; margin-top: 0; margin-bottom: 0; page-break-before: auto; page-break-inside: auto; page-break-after: auto; }
aside section h1.fb2-title p, aside section h2.fb2-title p, aside section h3.fb2-title p, aside section h4.fb2-title p, aside section h5.fb2-title p, aside section h6.fb2-title p { display: inline; text-align: start; text-indent: 0; }
table { font-size: 80%; margin: 3px; border-spacing: 1px; }
td, th { text-indent: 0; padding: 3px; }
th { font-weight: bold; }
table > caption { text-indent: 0; padding: 4px; }
"#;

const LEGACY_DOC: &str = r#"
body { text-align: left; }
p { padding-bottom: 0.65em; }
h1, h2, h3 { font-weight: bold; page-break-after: avoid; }
blockquote { padding-left: 1em; }
"#;

// KOReader's dict.css styles paragraphs and entry titles but leaves generic
// HTML headings at the document's normal size and weight. Override Reader's
// semantic heading fallback so those tags do not consume extra page height.
const LEGACY_DICTIONARY: &str = r#"
body { text-align: left; font-size: 90%; }
p { text-align: justify; text-indent: 1.2em; margin-top: 0.5em; margin-bottom: 0.5em; }
title { text-align: center; text-indent: 0; font-size: 120%; font-weight: bold; hyphens: none; margin-top: 1em; margin-bottom: 1em; }
h1, h2, h3, h4, h5, h6 { font-size: 100%; font-weight: normal; }
emphasis, i { font-style: italic; }
strong, b { font-weight: bold; }
"#;

const LEGACY_HTML: &str = r#"
body { text-align: left; }
p { padding-bottom: 0.8em; }
h1, h2, h3, h4, h5, h6 { font-weight: bold; }
blockquote, pre { padding: 0.5em 1em; }
pre, code, tt, kbd, samp { font-family: monospace; }
"#;

const LEGACY_RTF: &str = r#"
body { text-align: justify; }
p { text-indent: 1em; padding-bottom: 0.25em; }
h1, h2, h3 { font-weight: bold; page-break-after: avoid; }
pre, code { font-family: monospace; text-align: left; }
"#;

const LEGACY_TXT: &str = r#"
body { text-align: left; text-indent: 0; }
p { text-indent: 0; padding-bottom: 0.35em; }
pre, code { font-family: monospace; text-align: left; }
"#;

// Reader-authored supported subset of the classic CRE stylesheet shared by
// the CHM, DOC, HTML, RTF and TXT compatibility choices. These declarations
// follow each selected sheet so its older coarse rules cannot override the
// common reading structure. Unsupported CRE-specific properties are tracked
// separately instead of being silently represented here.
const LEGACY_CLASSIC: &str = r#"
body { text-align: justify; text-indent: 0; margin: 0; }
p { text-align: justify; text-indent: 1.2em; margin-top: 0; margin-bottom: 0; padding-top: 0; padding-bottom: 0; }
title p, subtitle p { text-align: center; text-indent: 0; }
title { font-size: 110%; font-weight: bold; text-align: center; text-indent: 0; hyphens: none; page-break-before: always; page-break-inside: avoid; page-break-after: avoid; margin-top: 0.7em; margin-bottom: 0.5em; }
subtitle { font-weight: bold; font-style: italic; text-align: center; text-indent: 0; hyphens: none; page-break-inside: avoid; page-break-after: avoid; margin-top: 0.3em; margin-bottom: 0.3em; }
h1, h2 { text-align: center; text-indent: 0; font-weight: bold; hyphens: none; page-break-before: always; page-break-inside: avoid; page-break-after: avoid; padding: 10px; margin-top: 0.5em; margin-bottom: 0.5em; }
h1 { font-size: 150%; }
h2 { font-size: 135%; }
h3, h4, h5, h6 { text-align: center; text-indent: 0; font-weight: bold; hyphens: none; page-break-inside: avoid; page-break-after: avoid; margin-top: 0.5em; margin-bottom: 0.3em; }
h3 { font-size: 125%; }
h4 { font-size: 125%; font-style: italic; }
h5 { font-size: 115%; font-style: italic; }
h6 { font-size: 105%; font-style: italic; }
h1 p, h2 p, h3 p, h4 p, h5 p, h6 p { text-align: center; text-indent: 0; }
code, pre { white-space: pre; text-align: left; font-family: monospace; }
pre { padding: 0; margin-top: 0.5em; margin-bottom: 0.5em; }
tt, samp, kbd { font-family: monospace; }
strong, b { font-weight: bold; }
emphasis, i, em, dfn, var { font-style: italic; }
u { text-decoration: underline; }
del, s, strike, strikethrough { text-decoration: line-through; }
small { font-size: 80%; }
big { font-size: 130%; }
nobr { white-space: nowrap; hyphens: none; }
epigraph p, cite p { text-align: left; text-indent: 0; }
epigraph { padding-left: 15%; padding-right: 1em; text-align: left; text-indent: 1em; font-style: italic; margin-top: 15px; margin-bottom: 25px; }
cite { padding-left: 5%; padding-right: 5%; font-style: italic; text-align: justify; margin-top: 20px; margin-bottom: 20px; }
v { text-align: left; text-indent: 1em hanging; hyphens: none; }
stanza { padding-left: 15%; text-align: left; font-style: italic; }
stanza + stanza { margin-top: 1em; }
poem { text-indent: 0; margin-top: 1em; margin-bottom: 1em; }
text-author { padding-left: 5%; font-weight: bold; font-style: italic; }
date { font-size: 80%; font-style: italic; text-align: center; }
annotation { padding-left: 5%; padding-right: 5%; font-size: 100%; font-style: italic; text-align: justify; text-indent: 1em; }
body[name="notes"] { font-size: 80%; }
body[name="notes"] section title { display: run-in; text-align: left; font-size: 110%; font-weight: bold; page-break-before: auto; page-break-inside: auto; page-break-after: auto; }
body[name="notes"] section title p { display: inline; text-align: left; text-indent: 0; }
hr { height: 2px; background-color: #808080; margin: 0.5em auto; }
"#;
