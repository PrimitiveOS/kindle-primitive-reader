//! A lookup starts with a preview of the text and chosen provider over the current page.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Instant;

#[cfg(test)]
use primitive_app::HEIGHT;
use primitive_app::{Change, WIDTH, with_storage};
use primitive_ui::{
    BODY, CAPTION, Canvas, Editor, GrayImage, Input, Layout, PageTurn, Pager, Press, Rect,
    keyboard_key,
};
use serde::{Deserialize, Serialize};

use super::{Action, Item, Reader, Screen};
use crate::Result;
use crate::online_lookup::{
    Article, ImageJob, ImageRequest, Job, LanguageLink, MAX_PICTURES, MAX_TEXT_BYTES, Picture,
    Request, Service, language,
};

const SHEET: Rect = Rect::new(58, 284, WIDTH as i32 - 116, 1122);
pub(super) const CLOSE: Rect = Rect::new(986, 318, 180, 102);
const TOPIC: Rect = Rect::new(100, 452, 1064, 110);
const PROVIDER: Rect = Rect::new(100, 597, 444, 108);
const FROM: Rect = Rect::new(562, 597, 283, 108);
const TO: Rect = Rect::new(865, 597, 300, 108);
const BODY_RECT: Rect = Rect::new(106, 566, 1048, 542);
const LANGUAGE_MODE: Rect = Rect::new(722, 570, 414, 46);
const PREV: Rect = Rect::new(100, 1238, 190, 110);
const NEXT: Rect = Rect::new(302, 1238, 190, 110);
const ALTERNATE: Rect = Rect::new(504, 1238, 210, 110);
const LANGUAGES: Rect = Rect::new(726, 1238, 210, 110);
const SUBMIT: Rect = Rect::new(948, 1238, 218, 110);
const THUMB: Rect = Rect::new(946, 449, 220, 109);
const GALLERY: Rect = Rect::new(106, 567, 1048, 479);
const CAPTION_AREA: Rect = Rect::new(106, 1065, 1048, 138);
const IMAGE_PAGER: Rect = Rect::new(100, 1238, 1066, 110);
const CLEAR_HISTORY_PANEL: Rect = Rect::new(155, 595, 954, 455);
const CLEAR_HISTORY_CANCEL: Rect = Rect::new(214, 914, 326, 100);
const CLEAR_HISTORY_ACCEPT: Rect = Rect::new(632, 914, 400, 100);
const BODY_LINES: usize = 10;
const LANGUAGE_PAGE_SIZE: usize = 10;
const MAX_WIKIPEDIA_LANGUAGES: usize = 32;
// The shared canvas lays out 36 px BODY text at 1.25 em per line.
const BODY_LINE: i32 = 45;
const FIGURE_GAP: i32 = 18;
const PHOTO_LIMIT: Rect = Rect::new(0, 0, BODY_RECT.w / 2, 5 * BODY_LINE - FIGURE_GAP);

// Keep the article's physical column width and line breaks across rotations.
// Moving the shorter request preview with the results keeps its header in place.
#[derive(Clone, Copy, Default)]
struct SheetPosition {
    x: i32,
    y: i32,
}

impl SheetPosition {
    fn new(viewport: crate::session::ReadingViewport) -> Self {
        let (width, height) = viewport.dimensions();
        Self {
            x: (width as i32 - WIDTH as i32) / 2,
            y: (height as i32 - SHEET.bottom() - 28).min(0),
        }
    }

    fn rect(self, local: Rect) -> Rect {
        Rect::new(local.x + self.x, local.y + self.y, local.w, local.h)
    }

    fn local(self, x: f32, y: f32) -> (f32, f32) {
        (x - self.x as f32, y - self.y as f32)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Languages {
    pub wikipedia: String,
    #[serde(default)]
    pub wikipedia_languages: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wikipedia_last_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wikipedia_save_directory: Option<String>,
    pub source: String,
    pub target: String,
    pub translator: Service,
    pub forget_queries: bool,
    #[serde(default)]
    pub show_romanizations: bool,
    pub show_wiki_image: bool,
    pub show_wiki_more: bool,
}

impl Default for Languages {
    fn default() -> Self {
        Self {
            wikipedia: "auto".into(),
            wikipedia_languages: Vec::new(),
            wikipedia_last_language: None,
            wikipedia_save_directory: None,
            source: "auto".into(),
            target: "en".into(),
            translator: Service::Google,
            forget_queries: false,
            show_romanizations: false,
            show_wiki_image: true,
            show_wiki_more: true,
        }
    }
}

impl Languages {
    pub fn normalize(&mut self) {
        if self.wikipedia != "auto" && !language(&self.wikipedia) {
            self.wikipedia = "en".into();
        }
        self.wikipedia_languages = normalize_wikipedia_languages(&self.wikipedia_languages);
        self.wikipedia_last_language = self
            .wikipedia_last_language
            .take()
            .map(|code| code.trim().to_ascii_lowercase())
            .filter(|code| language(code));
        self.wikipedia_save_directory = self
            .wikipedia_save_directory
            .as_deref()
            .and_then(|path| normalize_wikipedia_save_directory(path).ok().flatten());
        if !language(&self.target) {
            self.target = "en".into();
        }
        if !language(&self.source) && self.source != "auto" {
            self.source = "auto".into();
        }
        if self.translator == Service::Wikipedia {
            self.translator = Service::Google;
        }
    }
}

fn normalize_wikipedia_languages(values: &[String]) -> Vec<String> {
    let mut normalized = Vec::with_capacity(values.len().min(MAX_WIKIPEDIA_LANGUAGES));
    for value in values.iter().take(MAX_WIKIPEDIA_LANGUAGES * 4) {
        let code = value.trim().to_ascii_lowercase();
        if language(&code) && !normalized.contains(&code) {
            normalized.push(code);
            if normalized.len() == MAX_WIKIPEDIA_LANGUAGES {
                break;
            }
        }
    }
    normalized
}

fn parse_wikipedia_languages(value: &str) -> std::result::Result<Vec<String>, String> {
    if value.len() > 1024 {
        return Err("Use at most 32 Wikipedia language codes.".into());
    }
    let mut languages = Vec::new();
    for part in value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|part| !part.is_empty())
    {
        let code = part.to_ascii_lowercase();
        if !language(&code) {
            return Err(format!("{part} is not a valid language code."));
        }
        if !languages.contains(&code) {
            if languages.len() == MAX_WIKIPEDIA_LANGUAGES {
                return Err("Use at most 32 Wikipedia language codes.".into());
            }
            languages.push(code);
        }
    }
    Ok(languages)
}

fn normalize_wikipedia_save_directory(
    value: &str,
) -> std::result::Result<Option<String>, &'static str> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value == "." {
        return Ok(Some(value.to_owned()));
    }
    if value.len() > 512
        || value.contains('\\')
        || value.contains(':')
        || value.chars().any(char::is_control)
        || value.split('/').any(|component| {
            component.is_empty() || matches!(component, "." | "..") || component.len() > 255
        })
    {
        return Err("Use a folder path relative to Documents, such as Wikipedia/History.");
    }
    Ok(Some(value.to_owned()))
}

#[derive(Clone, Copy)]
enum Field {
    Topic,
    From,
    To,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LanguageField {
    Source,
    Target,
}

impl LanguageField {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Source => "Source language",
            Self::Target => "Target language",
        }
    }

    fn editor_field(self) -> Field {
        match self {
            Self::Source => Field::From,
            Self::Target => Field::To,
        }
    }
}

// Google Translate target-language catalog captured from its public language-list
// endpoint on 2026-12-01. Auto-detect is a separate source-only choice.
const TRANSLATION_LANGUAGES: &[(&str, &str)] = &[
    ("ab", "Abkhaz"),
    ("ace", "Acehnese"),
    ("ach", "Acholi"),
    ("aa", "Afar"),
    ("af", "Afrikaans"),
    ("sq", "Albanian"),
    ("alz", "Alur"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("hy", "Armenian"),
    ("as", "Assamese"),
    ("av", "Avar"),
    ("awa", "Awadhi"),
    ("ay", "Aymara"),
    ("az", "Azerbaijani"),
    ("ban", "Balinese"),
    ("bal", "Baluchi"),
    ("bm", "Bambara"),
    ("bci", "Baoulé"),
    ("ba", "Bashkir"),
    ("eu", "Basque"),
    ("btx", "Batak Karo"),
    ("bts", "Batak Simalungun"),
    ("bbc", "Batak Toba"),
    ("be", "Belarusian"),
    ("bem", "Bemba"),
    ("bn", "Bengali"),
    ("bew", "Betawi"),
    ("bho", "Bhojpuri"),
    ("bik", "Bikol"),
    ("bs", "Bosnian"),
    ("br", "Breton"),
    ("bg", "Bulgarian"),
    ("bua", "Buryat"),
    ("yue", "Cantonese"),
    ("ca", "Catalan"),
    ("ceb", "Cebuano"),
    ("ch", "Chamorro"),
    ("ce", "Chechen"),
    ("ny", "Chichewa"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("chk", "Chuukese"),
    ("cv", "Chuvash"),
    ("co", "Corsican"),
    ("crh", "Crimean Tatar (Cyrillic)"),
    ("crh-Latn", "Crimean Tatar (Latin)"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("fa-AF", "Dari"),
    ("dv", "Dhivehi"),
    ("din", "Dinka"),
    ("doi", "Dogri"),
    ("dov", "Dombe"),
    ("nl", "Dutch"),
    ("dyu", "Dyula"),
    ("dz", "Dzongkha"),
    ("en", "English"),
    ("eo", "Esperanto"),
    ("et", "Estonian"),
    ("ee", "Ewe"),
    ("fo", "Faroese"),
    ("fj", "Fijian"),
    ("tl", "Filipino"),
    ("fi", "Finnish"),
    ("fon", "Fon"),
    ("fr", "French"),
    ("fr-CA", "French (Canada)"),
    ("fy", "Frisian"),
    ("fur", "Friulian"),
    ("ff", "Fulani"),
    ("gaa", "Ga"),
    ("gl", "Galician"),
    ("ka", "Georgian"),
    ("de", "German"),
    ("el", "Greek"),
    ("gn", "Guarani"),
    ("gu", "Gujarati"),
    ("ht", "Haitian Creole"),
    ("cnh", "Hakha Chin"),
    ("ha", "Hausa"),
    ("haw", "Hawaiian"),
    ("iw", "Hebrew"),
    ("hil", "Hiligaynon"),
    ("hi", "Hindi"),
    ("hmn", "Hmong"),
    ("hu", "Hungarian"),
    ("hrx", "Hunsrik"),
    ("iba", "Iban"),
    ("is", "Icelandic"),
    ("ig", "Igbo"),
    ("ilo", "Ilocano"),
    ("id", "Indonesian"),
    ("iu-Latn", "Inuktut (Latin)"),
    ("iu", "Inuktut (Syllabics)"),
    ("ga", "Irish"),
    ("it", "Italian"),
    ("jam", "Jamaican Patois"),
    ("ja", "Japanese"),
    ("jw", "Javanese"),
    ("kac", "Jingpo"),
    ("kl", "Kalaallisut"),
    ("kn", "Kannada"),
    ("kr", "Kanuri"),
    ("pam", "Kapampangan"),
    ("kk", "Kazakh"),
    ("kha", "Khasi"),
    ("km", "Khmer"),
    ("cgg", "Kiga"),
    ("kg", "Kikongo"),
    ("rw", "Kinyarwanda"),
    ("ktu", "Kituba"),
    ("trp", "Kokborok"),
    ("kv", "Komi"),
    ("gom", "Konkani"),
    ("ko", "Korean"),
    ("kri", "Krio"),
    ("ku", "Kurdish (Kurmanji)"),
    ("ckb", "Kurdish (Sorani)"),
    ("ky", "Kyrgyz"),
    ("lo", "Lao"),
    ("ltg", "Latgalian"),
    ("la", "Latin"),
    ("lv", "Latvian"),
    ("lij", "Ligurian"),
    ("li", "Limburgish"),
    ("ln", "Lingala"),
    ("lt", "Lithuanian"),
    ("lmo", "Lombard"),
    ("lg", "Luganda"),
    ("luo", "Luo"),
    ("lb", "Luxembourgish"),
    ("mk", "Macedonian"),
    ("mad", "Madurese"),
    ("mai", "Maithili"),
    ("mak", "Makassar"),
    ("mg", "Malagasy"),
    ("ms", "Malay"),
    ("ms-Arab", "Malay (Jawi)"),
    ("ml", "Malayalam"),
    ("mt", "Maltese"),
    ("mam", "Mam"),
    ("gv", "Manx"),
    ("mi", "Maori"),
    ("mr", "Marathi"),
    ("mh", "Marshallese"),
    ("mwr", "Marwadi"),
    ("mfe", "Mauritian Creole"),
    ("chm", "Meadow Mari"),
    ("mni-Mtei", "Meiteilon (Manipuri)"),
    ("min", "Minang"),
    ("lus", "Mizo"),
    ("mn", "Mongolian"),
    ("my", "Myanmar (Burmese)"),
    ("nhe", "Nahuatl (Eastern Huasteca)"),
    ("ndc-ZW", "Ndau"),
    ("nr", "Ndebele (South)"),
    ("new", "Nepalbhasa (Newari)"),
    ("ne", "Nepali"),
    ("bm-Nkoo", "NKo"),
    ("no", "Norwegian"),
    ("nus", "Nuer"),
    ("oc", "Occitan"),
    ("or", "Odia (Oriya)"),
    ("om", "Oromo"),
    ("os", "Ossetian"),
    ("pag", "Pangasinan"),
    ("pap", "Papiamento"),
    ("ps", "Pashto"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese (Brazil)"),
    ("pt-PT", "Portuguese (Portugal)"),
    ("pa", "Punjabi (Gurmukhi)"),
    ("pa-Arab", "Punjabi (Shahmukhi)"),
    ("qu", "Quechua"),
    ("kek", "Qʼeqchiʼ"),
    ("rom", "Romani"),
    ("ro", "Romanian"),
    ("rn", "Rundi"),
    ("ru", "Russian"),
    ("se", "Sami (North)"),
    ("sm", "Samoan"),
    ("sg", "Sango"),
    ("sa", "Sanskrit"),
    ("sat-Latn", "Santali (Latin)"),
    ("sat", "Santali (Ol Chiki)"),
    ("gd", "Scots Gaelic"),
    ("nso", "Sepedi"),
    ("sr", "Serbian"),
    ("st", "Sesotho"),
    ("crs", "Seychellois Creole"),
    ("shn", "Shan"),
    ("sn", "Shona"),
    ("scn", "Sicilian"),
    ("szl", "Silesian"),
    ("sd", "Sindhi"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("so", "Somali"),
    ("es", "Spanish"),
    ("su", "Sundanese"),
    ("sus", "Susu"),
    ("sw", "Swahili"),
    ("ss", "Swati"),
    ("sv", "Swedish"),
    ("ty", "Tahitian"),
    ("tg", "Tajik"),
    ("ber-Latn", "Tamazight"),
    ("ber", "Tamazight (Tifinagh)"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("tet", "Tetum"),
    ("th", "Thai"),
    ("bo", "Tibetan"),
    ("ti", "Tigrinya"),
    ("tiv", "Tiv"),
    ("tpi", "Tok Pisin"),
    ("to", "Tongan"),
    ("lua", "Tshiluba"),
    ("ts", "Tsonga"),
    ("tn", "Tswana"),
    ("tcy", "Tulu"),
    ("tum", "Tumbuka"),
    ("tr", "Turkish"),
    ("tk", "Turkmen"),
    ("tyv", "Tuvan"),
    ("ak", "Twi"),
    ("udm", "Udmurt"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("ug", "Uyghur"),
    ("uz", "Uzbek"),
    ("ve", "Venda"),
    ("vec", "Venetian"),
    ("vi", "Vietnamese"),
    ("war", "Waray"),
    ("cy", "Welsh"),
    ("wo", "Wolof"),
    ("xh", "Xhosa"),
    ("sah", "Yakut"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
    ("yua", "Yucatec Maya"),
    ("zap", "Zapotec"),
    ("zu", "Zulu"),
];

fn translation_language_label(code: &str) -> String {
    if code == "auto" {
        return "Auto-detect".into();
    }
    let canonical = match code {
        "zh" | "zh_CN" => "zh-CN",
        "zh_TW" => "zh-TW",
        "he" => "iw",
        "fil" => "tl",
        _ => code,
    };
    let name = TRANSLATION_LANGUAGES
        .iter()
        .find_map(|(candidate, name)| (*candidate == canonical).then_some(*name));
    name.map_or_else(
        || format!("Other ({})", code.to_uppercase()),
        |name| format!("{name} ({code})"),
    )
}

impl Field {
    fn title(self) -> &'static str {
        match self {
            Self::Topic => "Wikipedia topic",
            Self::From => "Source language",
            Self::To => "Lookup language",
        }
    }
}

#[derive(Default)]
struct Media {
    job: Option<ImageJob>,
    results: BTreeMap<usize, Vec<Picture>>,
    current: Option<usize>,
    show_caption: bool,
}

struct Introductions {
    request: Request,
    articles: Vec<Article>,
    article: usize,
    pages: ArticlePages,
    media: Media,
}

pub(super) struct Panel {
    pub request: Request,
    back: Screen,
    edit_return: Screen,
    history_ordinal: Option<usize>,
    field: Field,
    pub job: Option<Job>,
    introductions: Option<Introductions>,
    pub message: Option<String>,
    articles: Vec<Article>,
    article: usize,
    language_menu: bool,
    edition_menu: bool,
    language_page: usize,
    editions: Vec<String>,
    pages: ArticlePages,
    media: Media,
}

impl Panel {
    fn new(request: Request, back: Screen, editions: Vec<String>) -> Self {
        Self {
            request,
            back,
            edit_return: Screen::OnlineLookup,
            history_ordinal: None,
            field: Field::Topic,
            job: None,
            introductions: None,
            message: None,
            articles: Vec::new(),
            article: 0,
            language_menu: false,
            edition_menu: false,
            language_page: 0,
            editions,
            pages: ArticlePages::default(),
            media: Media::default(),
        }
    }

    fn sheet(&self) -> Rect {
        if self.articles.is_empty() {
            Rect { h: 752, ..SHEET }
        } else {
            SHEET
        }
    }

    fn submit(&self) -> Rect {
        if self.articles.is_empty() {
            Rect { y: 886, ..SUBMIT }
        } else {
            SUBMIT
        }
    }

    fn page_count(&self) -> usize {
        self.pages.frames.borrow().len().max(1)
    }

    fn language_page_count(&self) -> usize {
        let count = if self.edition_menu {
            self.editions.len()
        } else {
            self.articles
                .get(self.article)
                .map_or(0, |article| article.languages.len())
        };
        count.div_ceil(LANGUAGE_PAGE_SIZE).max(1)
    }

    fn step_language_page(&mut self, step: isize) -> Change {
        let page = self.language_page as isize + step;
        if !(0..self.language_page_count() as isize).contains(&page) {
            return Change::None;
        }
        self.language_page = page as usize;
        Change::Partial
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.job
            .as_ref()
            .map(|job| job.poll_at)
            .into_iter()
            .chain(self.media.job.as_ref().map(|job| job.poll_at))
            .min()
    }

    pub(super) fn cancel_for_sleep(&mut self) {
        if self.job.take().is_some() {
            self.message = Some("Lookup cancelled when Reader went to sleep.".into());
        }
        self.media.job.take();
    }

    fn start_media(&mut self, prefs: &Languages) {
        self.media.job.take();
        self.media.current = None;
        self.media.show_caption = false;
        if self.request.service != Service::Wikipedia
            || !prefs.show_wiki_image
            || self.media.results.contains_key(&self.article)
        {
            return;
        }
        let Some(article) = self.articles.get(self.article) else {
            return;
        };
        let more = self.request.full_article && prefs.show_wiki_more;
        if more || article.thumbnail.is_some() {
            self.media.job = ImageJob::start_images(&ImageRequest {
                title: article.title.clone(),
                language: self.request.to.clone(),
                lead: article.thumbnail.clone(),
                more,
            })
            .ok();
        }
    }

    fn select_language(&mut self, index: usize) -> bool {
        let Some(link) = self
            .articles
            .get(self.article)
            .and_then(|article| article.languages.get(index))
            .cloned()
        else {
            return false;
        };
        if self.introductions.is_none() {
            self.introductions = Some(Introductions {
                request: self.request.clone(),
                articles: std::mem::take(&mut self.articles),
                article: self.article,
                pages: std::mem::take(&mut self.pages),
                media: std::mem::take(&mut self.media),
            });
        }
        self.request.text = link.title;
        self.request.to = link.code;
        self.request.full_article = true;
        self.articles.clear();
        self.article = 0;
        self.pages = ArticlePages::default();
        self.media = Media::default();
        self.language_menu = false;
        self.edition_menu = false;
        self.language_page = 0;
        true
    }

    fn select_edition(&mut self, index: usize) -> Option<String> {
        let language = self.editions.get(index)?.clone();
        if self.request.to == language {
            self.language_menu = false;
            self.edition_menu = false;
            self.language_page = 0;
            return Some(language);
        }
        let article = self.articles.get(self.article)?;
        let title = article
            .languages
            .iter()
            .find(|link| link.code.eq_ignore_ascii_case(&language))
            .map_or_else(|| article.title.clone(), |link| link.title.clone());
        if self.introductions.is_none() {
            self.introductions = Some(Introductions {
                request: self.request.clone(),
                articles: std::mem::take(&mut self.articles),
                article: self.article,
                pages: std::mem::take(&mut self.pages),
                media: std::mem::take(&mut self.media),
            });
        }
        self.request.text = title;
        self.request.to = language.clone();
        self.request.full_article = true;
        self.articles.clear();
        self.article = 0;
        self.pages = ArticlePages::default();
        self.media = Media::default();
        self.language_menu = false;
        self.edition_menu = false;
        self.language_page = 0;
        Some(language)
    }

    fn poll_media(&mut self, now: Instant) -> Option<Change> {
        let job = self.media.job.as_mut()?;
        if now < job.poll_at {
            return None;
        }
        let result = job.poll(now)?;
        self.media.job.take();
        let images: Vec<_> = result
            .unwrap_or_default()
            .into_iter()
            .take(MAX_PICTURES)
            .filter(Picture::valid)
            .collect();
        let changed = !images.is_empty();
        self.media.results.insert(self.article, images);
        Some(if changed {
            Change::Partial
        } else {
            Change::None
        })
    }

    fn images(&self) -> &[Picture] {
        self.media
            .results
            .get(&self.article)
            .map_or(&[], Vec::as_slice)
    }

    fn step_image(&mut self, step: isize) -> Change {
        if let Some(next) = self
            .media
            .current
            .and_then(|index| index.checked_add_signed(step))
            .filter(|&index| index < self.images().len())
        {
            self.media.current = Some(next);
            return Change::Partial;
        }
        Change::None
    }

    fn step_page(&mut self, step: isize) -> Change {
        let Some(next) = self
            .pages
            .index
            .get()
            .checked_add_signed(step)
            .filter(|&p| p < self.page_count())
        else {
            return Change::None;
        };
        self.pages.index.set(next);
        self.media.show_caption = false;
        Change::Partial
    }

    fn image_at(&self, position: SheetPosition, x: f32, y: f32) -> Option<usize> {
        let (x, y) = position.local(x, y);
        if self.request.full_article {
            return self
                .pages
                .current()?
                .figure
                .filter(|figure| figure.photo.contains(x, y))
                .map(|figure| figure.picture);
        }
        (THUMB.contains(x, y) && !self.images().is_empty()).then_some(0)
    }
}

#[derive(Clone, Copy)]
struct Figure {
    picture: usize,
    photo: Rect,
    beside: Rect,
    below: Rect,
    split: usize,
    wrapped_lines: usize,
}

#[derive(Clone)]
struct ArticlePage {
    source: Range<usize>,
    figure: Option<Figure>,
}

#[derive(Default)]
struct ArticlePages {
    index: Cell<usize>,
    pictures: Cell<Option<usize>>,
    frames: RefCell<Vec<ArticlePage>>,
}

impl ArticlePages {
    fn current(&self) -> Option<ArticlePage> {
        self.frames.borrow().get(self.index.get()).cloned()
    }

    fn prepare(&self, canvas: &mut Canvas, text: &str, pictures: &[Picture]) {
        if self.pictures.get() == Some(pictures.len()) {
            return;
        }
        // Keep the first byte of the currently displayed page in view when
        // background images change line widths and therefore page boundaries.
        let anchor = self.current().map_or(0, |page| page.source.start);
        let mut frames = self.frames.borrow_mut();
        *frames = article_pages(canvas, text, pictures);
        self.index.set(
            frames
                .iter()
                .position(|page| page.source.contains(&anchor))
                .unwrap_or(0),
        );
        self.pictures.set(Some(pictures.len()));
    }
}

fn article_pages(canvas: &mut Canvas, text: &str, pictures: &[Picture]) -> Vec<ArticlePage> {
    let mut pages = Vec::new();
    let mut start = 0;
    for (index, picture) in pictures.iter().enumerate() {
        if start >= text.len() {
            break;
        }
        let (width, height) = fitted_picture_size(PHOTO_LIMIT, picture);
        // Keep a usable touch and caption area even for a small raster.
        let width = (width as i32).max(250);
        let height = (height as i32).max(122);
        let wrapped_lines = (height + FIGURE_GAP + BODY_LINE - 1) / BODY_LINE;
        let photo = Rect::new(BODY_RECT.right() - width, BODY_RECT.y, width, height);
        let beside = Rect::new(
            BODY_RECT.x,
            BODY_RECT.y,
            photo.x - BODY_RECT.x - FIGURE_GAP,
            wrapped_lines * BODY_LINE,
        );
        let below = Rect::new(
            BODY_RECT.x,
            beside.bottom(),
            BODY_RECT.w,
            BODY_RECT.h - beside.h,
        );
        let wrapped_lines = wrapped_lines as usize;
        let split = start + page_end(canvas, beside, &text[start..], wrapped_lines);
        let end = split + page_end(canvas, below, &text[split..], BODY_LINES - wrapped_lines);
        pages.push(ArticlePage {
            source: start..end,
            figure: Some(Figure {
                picture: index,
                photo,
                beside,
                below,
                split,
                wrapped_lines,
            }),
        });
        start = end;
    }
    pages.extend(
        canvas
            .text_pages(BODY_RECT, &text[start..], BODY.lines(BODY_LINES))
            .into_iter()
            .map(|range| ArticlePage {
                source: start + range.start..start + range.end,
                figure: None,
            }),
    );
    pages
}

fn page_end(canvas: &mut Canvas, rect: Rect, text: &str, lines: usize) -> usize {
    canvas
        .text_pages(rect, text, BODY.lines(lines).break_long_words())
        .first()
        .map_or(text.len(), |range| range.end)
}

impl Reader {
    pub(super) fn prepare_wikipedia_link(
        &mut self,
        target: super::link_taps::WikipediaTarget,
    ) -> Change {
        let request = Request {
            service: Service::Wikipedia,
            text: target.title,
            from: self.lookup_history.online_languages.source.clone(),
            to: target.language,
            full_article: true,
            with_romanization: false,
        };
        let editions = self.wikipedia_editions(&request.to);
        self.online = Some(Panel::new(request, self.screen, editions));
        self.show(Screen::OnlineLookup);
        self.sync_auto_turn(Instant::now());
        Change::Partial
    }

    pub(super) fn prepare_online(&mut self, wiki: bool, whole_page: bool) -> Result<()> {
        let selected = matches!(self.screen, Screen::Book | Screen::Fixed) && !whole_page;
        let text = if whole_page {
            if let Some(book) = &self.active {
                book.reading.visible_text()
            } else if let Some(fixed) = &self.fixed {
                fixed.reading.page_text(fixed.reading.page())?.text
            } else {
                return Err("Open a document first.".into());
            }
        } else if selected {
            let passage = self
                .pdf_selection
                .as_ref()
                .map(|s| s.text())
                .or_else(|| self.selection.as_ref().map(|s| s.text.as_str()))
                .unwrap_or("")
                .to_owned();
            crate::dictionary::clean_selection(&passage)
        } else {
            String::new()
        };
        if (selected || whole_page) && text.trim().is_empty() {
            return Err(
                "This page has no readable text. Recognize the page or select a passage.".into(),
            );
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err("This page is too long. Select a shorter passage.".into());
        }
        self.prepare_online_text(wiki, &text)
    }

    pub(super) fn prepare_online_text(&mut self, wiki: bool, text: &str) -> Result<()> {
        let book_wikipedia_language = wiki
            .then(|| {
                self.open_book_id()
                    .and_then(|id| self.library.state(id))
                    .and_then(|state| state.wikipedia_language.clone())
            })
            .flatten();
        let inferred_source = self.translation_source_hint(text);
        let prefs = &self.lookup_history.online_languages;
        let inferred_wikipedia_language =
            (wiki && book_wikipedia_language.is_none() && prefs.wikipedia == "auto").then(|| {
                prefs
                    .wikipedia_last_language
                    .clone()
                    .unwrap_or_else(|| self.wikipedia_language_hint(text))
            });
        let to = if wiki {
            book_wikipedia_language
                .or(inferred_wikipedia_language)
                .unwrap_or_else(|| prefs.wikipedia.clone())
        } else {
            prefs.target.clone()
        };
        let from = if prefs.source == "auto" {
            inferred_source
                .filter(|source| source != &to)
                .unwrap_or_else(|| "auto".into())
        } else {
            prefs.source.clone()
        };
        let request = Request {
            service: if wiki {
                Service::Wikipedia
            } else {
                prefs.translator
            },
            from,
            to,
            text: text.trim().to_owned(),
            full_article: false,
            with_romanization: !wiki && prefs.show_romanizations,
        };
        let edit_topic = wiki && request.text.is_empty();
        let back = self.screen;
        let editions = self.wikipedia_editions(&request.to);
        self.online = Some(Panel::new(request, back, editions));
        self.show(Screen::OnlineLookup);
        if edit_topic {
            self.edit_online(Field::Topic);
        }
        Ok(())
    }

    fn translation_source_hint(&self, text: &str) -> Option<String> {
        self.active_book_language_hint()
            .or_else(|| guess_source_language_from_script(text))
    }

    fn active_book_language_hint(&self) -> Option<String> {
        self.active
            .as_ref()
            .and_then(|book| {
                book.reading
                    .config
                    .settings
                    .typography
                    .main
                    .or(book.reading.probe.main_language)
            })
            .and_then(|language| {
                let primary = language.as_str().split('-').next()?.to_ascii_lowercase();
                let canonical = crate::typography_language::canonical_dictionary_language(&primary);
                crate::online_lookup::language(canonical).then(|| canonical.to_owned())
            })
    }

    fn wikipedia_language_hint(&self, text: &str) -> String {
        self.active_book_language_hint()
            .or_else(|| {
                self.lookup_history
                    .online_languages
                    .wikipedia_last_language
                    .clone()
            })
            .or_else(|| guess_source_language_from_script(text))
            .unwrap_or_else(|| {
                if self.controls.interface_language
                    == crate::app::interface_language::InterfaceLanguage::Vietnamese
                {
                    "vi".into()
                } else {
                    "en".into()
                }
            })
    }

    pub(super) fn online_history_items(&self) -> Vec<Item> {
        let mut items = vec![
            Item::new("Remember lookups", Action::ToggleOnlineHistory)
                .detail("Keep completed searches and translations on this Kindle"),
        ];
        if !self.lookup_history.online.is_empty() {
            items.push(Item::new(
                "Clear online history",
                Action::Show(Screen::ClearOnlineHistory),
            ));
        }
        items.extend(self.lookup_history.online.iter().enumerate().map(|(i, r)| {
            let title: String = r
                .text
                .split_whitespace()
                .take(12)
                .collect::<Vec<_>>()
                .join(" ");
            let detail = format!("{} · {}", r.service.name(), r.to.to_uppercase());
            let detail = self
                .lookup_history
                .online_time(i)
                .and_then(crate::mark_time::local_datetime)
                .map_or(detail.clone(), |time| format!("{detail} · {time}"));
            Item::new(title, Action::RepeatOnline(i)).detail(detail)
        }));
        items
    }

    pub(super) fn translation_settings_items(&self) -> Vec<Item> {
        vec![
            Item::new(
                "Source language",
                Action::OpenTranslationLanguagePicker(LanguageField::Source),
            )
            .detail(translation_language_label(
                &self.lookup_history.online_languages.source,
            )),
            Item::new(
                "Target language",
                Action::OpenTranslationLanguagePicker(LanguageField::Target),
            )
            .detail(translation_language_label(
                &self.lookup_history.online_languages.target,
            )),
            Item::new("Show romanizations", Action::ToggleRomanizations)
                .detail("Show Latin text with Google Translate results"),
        ]
    }

    pub(super) fn open_translation_language_picker(
        &mut self,
        field: LanguageField,
        return_to: Screen,
    ) {
        self.translation_language_picker = Some((field, return_to));
        self.show(Screen::TranslationSettings);
    }

    pub(super) fn translation_language_items(&self) -> Vec<Item> {
        let Some((field, return_to)) = self.translation_language_picker else {
            return self.translation_settings_items();
        };
        let preferences = &self.lookup_history.online_languages;
        let service = if return_to == Screen::OnlineLookup {
            self.online
                .as_ref()
                .map_or(preferences.translator, |panel| panel.request.service)
        } else {
            preferences.translator
        };
        let request = (return_to == Screen::OnlineLookup)
            .then(|| self.online.as_ref())
            .flatten();
        let (selected, other) = request.map_or_else(
            || match field {
                LanguageField::Source => (preferences.source.as_str(), preferences.target.as_str()),
                LanguageField::Target => (preferences.target.as_str(), preferences.source.as_str()),
            },
            |panel| match field {
                LanguageField::Source => (panel.request.from.as_str(), panel.request.to.as_str()),
                LanguageField::Target => (panel.request.to.as_str(), panel.request.from.as_str()),
            },
        );
        let mut items = Vec::with_capacity(TRANSLATION_LANGUAGES.len() + 2);
        items.push(Item::new(
            self.controls.interface_language.text("Search languages"),
            Action::SearchReadingMenus,
        ));
        if field == LanguageField::Source {
            let available = service == Service::Google;
            let auto_action = if available {
                Action::SetTranslationLanguage(field, "auto".into())
            } else {
                Action::Heading
            };
            items.push(
                Item::new(
                    if selected == "auto" {
                        "✓ Auto-detect"
                    } else {
                        "Auto-detect"
                    },
                    auto_action,
                )
                .detail(if available {
                    "Use the book language when available, then detect from the text"
                } else {
                    "Choose Google Translate to use automatic detection"
                }),
            );
        }
        if return_to == Screen::OnlineLookup && self.online.is_some() {
            items.push(Item::new(
                "Enter another language code…",
                Action::EditTranslationLanguage(field),
            ));
        }
        for (code, name) in TRANSLATION_LANGUAGES {
            let is_selected = selected.eq_ignore_ascii_case(code);
            let valid_pair = !other.eq_ignore_ascii_case(code);
            let title = if is_selected {
                format!("✓ {name} ({code})")
            } else {
                format!("{name} ({code})")
            };
            let action = if valid_pair {
                Action::SetTranslationLanguage(field, (*code).into())
            } else {
                Action::Heading
            };
            let mut item = Item::new(title, action);
            if !valid_pair {
                item = item.detail("Choose a different source and target language");
            }
            items.push(item);
        }
        items
    }

    pub(super) fn set_translation_language(
        &mut self,
        field: LanguageField,
        value: &str,
    ) -> Result<()> {
        let Some((picker_field, return_to)) = self.translation_language_picker else {
            return Err("The language list is no longer open".into());
        };
        if picker_field != field {
            return Err("Choose a language from the open list".into());
        }
        let service = if return_to == Screen::OnlineLookup {
            self.online
                .as_ref()
                .map_or(self.lookup_history.online_languages.translator, |panel| {
                    panel.request.service
                })
        } else {
            self.lookup_history.online_languages.translator
        };
        let value = if value == "auto" {
            if field != LanguageField::Source || service != Service::Google {
                return Err("Auto-detect is available with Google Translate".into());
            }
            "auto".to_owned()
        } else if language(value) {
            value.to_owned()
        } else {
            return Err("Choose a supported language code".into());
        };
        let preferences = &self.lookup_history.online_languages;
        let other = if return_to == Screen::OnlineLookup {
            self.online.as_ref().map_or_else(
                || match field {
                    LanguageField::Source => preferences.target.as_str(),
                    LanguageField::Target => preferences.source.as_str(),
                },
                |panel| match field {
                    LanguageField::Source => panel.request.to.as_str(),
                    LanguageField::Target => panel.request.from.as_str(),
                },
            )
        } else {
            match field {
                LanguageField::Source => preferences.target.as_str(),
                LanguageField::Target => preferences.source.as_str(),
            }
        };
        if value != "auto" && value.eq_ignore_ascii_case(other) {
            return Err("Choose different source and target languages".into());
        }
        self.update_lookup_history(|history| match field {
            LanguageField::Source => history.online_languages.source = value.clone(),
            LanguageField::Target => history.online_languages.target = value.clone(),
        })?;
        if return_to == Screen::OnlineLookup
            && let Some(panel) = &mut self.online
        {
            match field {
                LanguageField::Source => panel.request.from.clone_from(&value),
                LanguageField::Target => panel.request.to.clone_from(&value),
            }
        }
        self.translation_language_picker = None;
        self.show(return_to);
        Ok(())
    }

    pub(super) fn edit_translation_language(&mut self, field: LanguageField) {
        let Some((picker_field, return_to)) = self.translation_language_picker.take() else {
            return;
        };
        if picker_field != field {
            self.translation_language_picker = Some((picker_field, return_to));
            return;
        }
        let Some(panel) = &mut self.online else {
            self.translation_language_picker = Some((picker_field, return_to));
            self.show(return_to);
            self.notice = Some("Open a translation first to enter a custom language code.".into());
            return;
        };
        panel.field = field.editor_field();
        panel.edit_return = return_to;
        let value = match field {
            LanguageField::Source => panel.request.from.as_str(),
            LanguageField::Target => panel.request.to.as_str(),
        };
        self.editor = Editor::new(24);
        self.editor.text = value.chars().take(24).collect();
        self.editor.caret = self.editor.text.len();
        self.show(Screen::OnlineEdit);
    }

    pub(super) fn wikipedia_settings_items(&self) -> Vec<Item> {
        if let Some(picker) = &self.wikipedia_folder_picker {
            return picker.items(
                self.controls.interface_language,
                Action::UseWikipediaDirectory,
                Action::BrowseWikipediaDirectory,
            );
        }
        let enabled = self.lookup_history.online_languages.show_wiki_image;
        let folder = self
            .lookup_history
            .online_languages
            .wikipedia_save_directory
            .as_deref()
            .map_or_else(
                || "Documents/Wikipedia".into(),
                |path| {
                    if path == "." {
                        "Documents".into()
                    } else {
                        format!("Documents/{path}")
                    }
                },
            );
        let preferred = if self
            .lookup_history
            .online_languages
            .wikipedia_languages
            .is_empty()
        {
            "Default and interface languages".into()
        } else {
            self.lookup_history
                .online_languages
                .wikipedia_languages
                .join(", ")
        };
        vec![
            Item::new(
                "Preferred article languages",
                Action::EditWikipediaLanguages,
            )
            .detail(preferred),
            Item::new(
                "Browse saved article folder",
                Action::ChooseWikipediaDirectory,
            )
            .detail("Choose a folder in Documents"),
            Item::new("Saved article folder", Action::EditWikipediaDirectory).detail(folder),
            Item::new("Show image in search results", Action::ToggleWikipediaImage)
                .detail("Include the lead image in Wikipedia lookups"),
            if enabled {
                Item::new(
                    "Show more images in full article",
                    Action::ToggleWikipediaMoreImages,
                )
                .detail("Include figures and gallery images")
            } else {
                Item::new("Show more images in full article", Action::Heading)
                    .detail("Turn on search result images first")
            },
        ]
    }

    fn preferred_wikipedia_languages(&self) -> Vec<String> {
        let mut preferred = self
            .lookup_history
            .online_languages
            .wikipedia_languages
            .clone();
        let configured = &self.lookup_history.online_languages.wikipedia;
        if configured != "auto" && language(configured) && !preferred.contains(configured) {
            preferred.push(configured.clone());
        }
        let interface = self
            .controls
            .interface_language
            .wikipedia_language_code()
            .to_owned();
        if !preferred.contains(&interface) {
            preferred.push(interface);
        }
        preferred
    }

    fn wikipedia_editions(&self, current: &str) -> Vec<String> {
        let prefs = &self.lookup_history.online_languages;
        let mut editions = prefs.wikipedia_languages.clone();
        if editions.is_empty() {
            if let Some(book) = self.active_book_language_hint() {
                editions.push(book);
            }
            let interface = self
                .controls
                .interface_language
                .wikipedia_language_code()
                .to_owned();
            if !editions.contains(&interface) {
                editions.push(interface);
            }
            editions.push("en".into());
        }
        for code in [
            (prefs.wikipedia != "auto").then_some(prefs.wikipedia.as_str()),
            prefs.wikipedia_last_language.as_deref(),
            Some(current),
        ]
        .into_iter()
        .flatten()
        {
            if language(code) && !editions.iter().any(|existing| existing == code) {
                editions.push(code.to_ascii_lowercase());
            }
        }
        editions
    }

    fn remember_wikipedia_language(&mut self, code: &str) {
        let code = code.to_ascii_lowercase();
        if let Err(error) = self.update_lookup_history(|history| {
            history.online_languages.wikipedia_last_language = Some(code.clone());
        }) {
            self.notice = Some(format!("Could not save the Wikipedia edition: {error}"));
        }
        if let Some(id) = self.open_book_id()
            && let Some(state) = self.library.state_mut(id)
        {
            state.wikipedia_language = Some(code);
            self.mark_book_changed();
        }
    }

    pub(super) fn edit_wikipedia_directory(&mut self) {
        self.editor = Editor::new(512);
        if let Some(path) = &self
            .lookup_history
            .online_languages
            .wikipedia_save_directory
        {
            self.editor.text = path.chars().take(512).collect();
            self.editor.caret = self.editor.text.len();
        }
        self.show(Screen::WikipediaDirectoryEdit);
    }

    pub(super) fn choose_wikipedia_directory(&mut self) -> Result<()> {
        let configured = self
            .lookup_history
            .online_languages
            .wikipedia_save_directory
            .as_deref()
            .map(|path| {
                if path == "." {
                    PathBuf::new()
                } else {
                    PathBuf::from(path)
                }
            })
            .unwrap_or_else(|| PathBuf::from("Wikipedia"));
        let directory = with_storage(|| self.library.browse_folder(&configured))
            .map(|_| configured)
            .unwrap_or_default();
        self.browse_wikipedia_directory(directory)
    }

    pub(super) fn browse_wikipedia_directory(&mut self, directory: PathBuf) -> Result<()> {
        let picker = super::book_archive::FolderPicker::load(&self.library, directory)?;
        self.list_page = 0;
        self.reading_list_anchor = None;
        self.wikipedia_folder_picker = Some(picker);
        if self.is_settings_child() {
            self.reveal_setting(0, self.items().len());
        }
        Ok(())
    }

    pub(super) fn use_wikipedia_directory(&mut self) -> Result<()> {
        let folder = self
            .wikipedia_folder_picker
            .as_ref()
            .ok_or("Choose a saved article folder")?
            .directory
            .clone();
        with_storage(|| self.library.browse_folder(&folder))?;
        let path = if folder.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            folder.to_string_lossy().into_owned()
        };
        self.wikipedia_folder_picker = None;
        self.save_wikipedia_directory(&path)
    }

    pub(super) fn edit_wikipedia_languages(&mut self) {
        self.editor = Editor::new(1024);
        self.editor.text = self
            .lookup_history
            .online_languages
            .wikipedia_languages
            .join(", ")
            .chars()
            .collect();
        self.editor.caret = self.editor.text.len();
        self.show(Screen::WikipediaLanguagePreferencesEdit);
    }

    pub(super) fn save_wikipedia_directory(&mut self, value: &str) -> Result<()> {
        let directory = normalize_wikipedia_save_directory(value).map_err(str::to_owned)?;
        self.update_lookup_history(|history| {
            history.online_languages.wikipedia_save_directory = directory;
        })?;
        self.list_page = 0;
        self.show(Screen::WikipediaSettings);
        Ok(())
    }

    pub(super) fn save_wikipedia_languages(&mut self, value: &str) -> Result<()> {
        let languages = parse_wikipedia_languages(value)?;
        self.update_lookup_history(|history| {
            history.online_languages.wikipedia_languages = languages;
        })?;
        self.show(Screen::WikipediaSettings);
        Ok(())
    }

    pub(super) fn draw_clear_lookup_history(&self, canvas: &mut Canvas) {
        let layout = self.navigation_layout();
        let (title, description) = if self.screen == Screen::ClearDictionaryHistory {
            (
                "Clear dictionary history?",
                "This removes recorded dictionary lookups from this Kindle.",
            )
        } else {
            (
                "Clear online lookup history?",
                "This removes the saved Wikipedia searches and translations from this Kindle.",
            )
        };
        canvas.popup(layout.centered(CLEAR_HISTORY_PANEL));
        canvas.text(
            layout.centered(Rect::new(214, 655, 840, 85)),
            title,
            BODY.bold(),
        );
        canvas.text(
            layout.centered(Rect::new(214, 755, 830, 126)),
            description,
            BODY.lines(3),
        );
        canvas.button(
            layout.centered(CLEAR_HISTORY_CANCEL),
            "Cancel",
            false,
            false,
        );
        canvas.button(
            layout.centered(CLEAR_HISTORY_ACCEPT),
            "Clear history",
            true,
            false,
        );
    }

    pub(super) fn clear_lookup_history_input(&mut self, input: Input) -> Change {
        let layout = self.navigation_layout();
        let (clear, back) = if self.screen == Screen::ClearDictionaryHistory {
            (Action::ClearDictionaryHistory, Screen::Dictionaries)
        } else {
            (Action::ClearOnlineHistory, Screen::OnlineHistory)
        };
        match input {
            Input::Tap(x, y) if layout.centered(CLEAR_HISTORY_ACCEPT).contains(x, y) => {
                match self.activate(clear) {
                    Ok(()) => Change::Partial,
                    Err(e) => self.report(e),
                }
            }
            Input::PageBack => {
                self.show(back);
                Change::Partial
            }
            Input::Tap(x, y)
                if layout.centered(CLEAR_HISTORY_CANCEL).contains(x, y)
                    || !layout.centered(CLEAR_HISTORY_PANEL).contains(x, y) =>
            {
                self.show(back);
                Change::Partial
            }
            _ => Change::None,
        }
    }

    pub(super) fn repeat_online(&mut self, index: usize) -> Result<()> {
        let r = self
            .lookup_history
            .online
            .get(index)
            .ok_or("This lookup is no longer in history.")?
            .clone();
        let editions = self.wikipedia_editions(&r.to);
        let mut panel = Panel::new(r, Screen::OnlineHistory, editions);
        panel.history_ordinal = Some(self.reading_list_ordinal());
        self.online = Some(panel);
        self.show(Screen::OnlineLookup);
        Ok(())
    }

    fn edit_online(&mut self, field: Field) {
        let return_to = self.screen;
        let Some(p) = self.online.as_mut() else {
            return;
        };
        p.field = field;
        p.edit_return = return_to;
        let (value, limit) = match field {
            Field::Topic => (p.request.text.as_str(), 150),
            Field::From => (p.request.from.as_str(), 24),
            Field::To
                if p.request.service == Service::Wikipedia
                    && self.lookup_history.online_languages.wikipedia == "auto" =>
            {
                ("auto", 24)
            }
            Field::To => (p.request.to.as_str(), 24),
        };
        self.editor = Editor::new(limit);
        self.editor.text = value.chars().take(limit).collect();
        self.editor.caret = self.editor.text.len();
        self.show(Screen::OnlineEdit);
    }

    pub(super) fn draw_online_editor(&self, canvas: &mut Canvas) {
        let Some(p) = &self.online else { return };
        let language = self.controls.interface_language;
        self.navigation_layout()
            .header(canvas, language.online_popup_text(p.field.title()));
        let width = canvas.bounds().w;
        canvas.single_line_field(
            Rect::new(40, 160, width - 80, 124),
            &self.editor,
            language.online_popup_text(p.field.title()),
            false,
        );
        let help = match p.field {
            Field::Topic => "Enter a word or a short phrase.",
            Field::From if p.request.service == Service::Google => {
                "Enter auto to detect the language, or a language code such as en, vi, fr or zh-CN."
            }
            Field::To if p.request.service == Service::Wikipedia => {
                "Enter auto to follow this book and interface language, or a Wikipedia language code such as en, vi or fr."
            }
            _ => "Enter a language code such as en, vi, fr or zh-CN.",
        };
        canvas.text(
            Rect::new(46, 324, width - 92, 180),
            self.notice
                .as_deref()
                .unwrap_or_else(|| language.online_popup_text(help)),
            CAPTION.lines(3),
        );
        canvas.keyboard(self.editor.layer, language.online_popup_text("Apply"), None);
    }

    pub(super) fn online_editor_input(&mut self, input: Input) -> Change {
        if matches!(input, Input::PageBack)
            || matches!(input,Input::Tap(x,y) if self.reading_editor_back().contains(x,y))
        {
            let (empty_topic, return_to) =
                self.online
                    .as_ref()
                    .map_or((false, Screen::OnlineLookup), |p| {
                        (
                            p.request.text.is_empty() && matches!(p.field, Field::Topic),
                            p.edit_return,
                        )
                    });
            if empty_topic {
                self.close_online()
            } else {
                self.show(return_to)
            }
            return Change::Partial;
        }
        let Input::Tap(x, y) = input else {
            return Change::None;
        };
        let (width, height) = self.reading_viewport().dimensions();
        let layout = Layout::new(width, height, 4, 5);
        let apply = self.controls.interface_language.online_popup_text("Apply");
        let Some(key) = keyboard_key(&layout, &self.editor, apply, x, y) else {
            return Change::None;
        };
        if !matches!(self.editor.press(key), Press::Go) {
            return Change::Partial;
        }
        let value = self.editor.string().trim().to_owned();
        let language_value = value.to_ascii_lowercase();
        let wikipedia_auto_target = self
            .online
            .as_ref()
            .filter(|p| {
                matches!(p.field, Field::To)
                    && p.request.service == Service::Wikipedia
                    && language_value == "auto"
            })
            .map(|p| self.wikipedia_language_hint(&p.request.text));
        let Some(p) = &mut self.online else {
            return Change::None;
        };
        if matches!(p.field, Field::Topic) {
            if value.is_empty() {
                return self.report("Enter a topic.");
            }
            p.request.text = value;
            p.request.full_article = false;
        } else {
            let value = language_value;
            let mut save_book_wikipedia_language = None;
            let wikipedia_auto = matches!(p.field, Field::To)
                && p.request.service == Service::Wikipedia
                && value == "auto";
            if !(language(&value)
                || matches!(p.field, Field::From)
                    && p.request.service == Service::Google
                    && value == "auto"
                || wikipedia_auto)
            {
                return self.report("Enter a valid language code.");
            }
            if p.request.service != Service::Wikipedia
                && value != "auto"
                && match p.field {
                    Field::From => value.eq_ignore_ascii_case(&p.request.to),
                    Field::To => value.eq_ignore_ascii_case(&p.request.from),
                    Field::Topic => false,
                }
            {
                return self.report("Choose different source and target languages.");
            }
            let mut prefs = self.lookup_history.online_languages.clone();
            match p.field {
                Field::From => {
                    p.request.from = value.clone();
                    prefs.source = value;
                }
                Field::To => {
                    if p.request.service == Service::Wikipedia {
                        p.request.to = wikipedia_auto_target
                            .clone()
                            .unwrap_or_else(|| value.clone());
                        prefs.wikipedia = value;
                        if prefs.wikipedia != "auto" {
                            prefs.wikipedia_last_language = Some(prefs.wikipedia.clone());
                        }
                        save_book_wikipedia_language =
                            Some((prefs.wikipedia != "auto").then(|| prefs.wikipedia.clone()));
                    } else {
                        p.request.to = value.clone();
                        prefs.target = value;
                    }
                }
                _ => unreachable!(),
            }
            if let Err(e) = self.update_lookup_history(|h| h.online_languages = prefs) {
                return self.report(e);
            }
            if let Some(language) = save_book_wikipedia_language
                && let Some(id) = self.open_book_id()
            {
                let mut changed = false;
                if let Some(state) = self.library.state_mut(id) {
                    state.wikipedia_language = language;
                    changed = true;
                }
                if changed {
                    self.mark_book_changed();
                }
            }
        }
        let return_to = self
            .online
            .as_ref()
            .map_or(Screen::OnlineLookup, |panel| panel.edit_return);
        self.show(return_to);
        Change::Partial
    }

    fn close_online(&mut self) {
        if let Some(p) = &mut self.online
            && p.media.current.take().is_some()
        {
            return;
        }
        if let Some(p) = &mut self.online
            && let Some(previous) = p.introductions.take()
        {
            p.job.take();
            p.media = previous.media;
            p.request = previous.request;
            p.articles = previous.articles;
            p.article = previous.article;
            p.pages = previous.pages;
            p.message = None;
            p.start_media(&self.lookup_history.online_languages);
            self.show(Screen::OnlineLookup);
            return;
        }
        let (back, history_ordinal) = self
            .online
            .take()
            .map_or((Screen::Library, None), |p| (p.back, p.history_ordinal));
        if self.return_to_reading_menu() {
            return;
        }
        self.show(back);
        if let Some(ordinal) = history_ordinal {
            self.restore_reading_list_ordinal(ordinal);
        }
        if back == Screen::Definition {
            self.restore_dictionary_online_return();
        }
    }

    pub(super) fn draw_online(&self, canvas: &mut Canvas) {
        let Some(p) = &self.online else { return };
        let r = &p.request;
        let language = self.controls.interface_language;
        let preferred_languages = self.preferred_wikipedia_languages();
        let position = SheetPosition::new(self.reading_viewport());
        canvas.popup(position.rect(p.sheet()));
        canvas.text(
            position.rect(Rect::new(104, 332, 846, 80)),
            r.service.name(),
            BODY.bold(),
        );
        canvas.button(
            position.rect(CLOSE),
            language.online_popup_text(if p.job.is_some() {
                "Cancel"
            } else if p.language_menu || p.introductions.is_some() || p.media.current.is_some() {
                "Back"
            } else {
                "Done"
            }),
            false,
            false,
        );
        if let Some(article) = p.articles.get(p.article) {
            if let Some(index) = p.media.current
                && let Some(picture) = p.images().get(index)
            {
                self.draw_wikipedia_picture(
                    canvas,
                    article,
                    picture,
                    index,
                    p.images().len(),
                    position,
                );
                return;
            }
            let mut title_rect = position.rect(TOPIC);
            if !r.full_article
                && let Some(picture) = p.images().first()
            {
                let thumbnail = position.rect(THUMB);
                title_rect.w = thumbnail.x - title_rect.x - 20;
                let pressed = canvas.control_pressed(thumbnail, false);
                canvas.panel(thumbnail, 16, 4, if pressed { 0 } else { 255 });
                let mut photo = thumbnail.inset(8);
                photo.w -= 54;
                draw_picture(canvas, photo, picture);
                let glyph = Rect::new(thumbnail.right() - 53, thumbnail.y + 35, 36, 36);
                canvas.icon(
                    glyph,
                    super::bar_icons::SEARCH,
                    if pressed { 255 } else { 0 },
                );
            }
            canvas.text(title_rect, &article.title, BODY.bold().lines(2));
            let display_text = article.display_text();
            let pictures = if r.full_article { p.images() } else { &[] };
            p.pages.prepare(canvas, &display_text, pictures);
            let current = p.pages.current();
            if p.language_menu {
                if p.edition_menu {
                    draw_edition_menu(
                        canvas,
                        &p.editions,
                        &r.to,
                        p.language_page,
                        position,
                        language.online_popup_text("Wikipedia editions"),
                    );
                } else {
                    let order = wikipedia_language_order(&article.languages, &preferred_languages);
                    draw_language_menu(
                        canvas,
                        &article.languages,
                        &order,
                        p.language_page,
                        position,
                        language.online_popup_text("Article versions"),
                    );
                }
                if r.full_article && !article.languages.is_empty() {
                    canvas.button(
                        position.rect(LANGUAGE_MODE),
                        if p.edition_menu {
                            language.online_popup_text("Article versions")
                        } else {
                            language.online_popup_text("Other editions")
                        },
                        false,
                        false,
                    );
                }
            } else if let Some(page) = &current {
                draw_article_page(
                    canvas,
                    &display_text,
                    page,
                    pictures,
                    p.media.show_caption,
                    position,
                );
            }
            let index = p.pages.index.get();
            let attribution = if r.service == Service::Wikipedia {
                format!("{}.wikipedia.org · Wikipedia contributors · CC BY-SA", r.to)
            } else {
                format!("{} · {} to {}", r.service.name(), r.from, r.to)
            };
            let footer = if p.language_menu {
                if p.edition_menu {
                    format!(
                        "Wikipedia editions · {}/{} · {} available",
                        p.language_page + 1,
                        p.language_page_count(),
                        p.editions.len()
                    )
                } else {
                    format!(
                        "Language versions · {}/{} · {} available",
                        p.language_page + 1,
                        p.language_page_count(),
                        article.languages.len()
                    )
                }
            } else {
                format!("{} / {}   ·   {attribution}", index + 1, p.page_count())
            };
            canvas.text(
                position.rect(Rect::new(108, 1135, 1038, 84)),
                &footer,
                CAPTION,
            );
            if p.language_menu {
                if p.language_page > 0 {
                    canvas.button(
                        position.rect(PREV),
                        language.online_popup_text("Previous"),
                        false,
                        false,
                    );
                }
                if p.language_page + 1 < p.language_page_count() {
                    canvas.button(
                        position.rect(NEXT),
                        language.online_popup_text("Next"),
                        false,
                        false,
                    );
                }
            } else if index > 0 {
                canvas.button(
                    position.rect(PREV),
                    language.online_popup_text("Previous"),
                    false,
                    false,
                );
            }
            if !p.language_menu && index + 1 < p.page_count() {
                canvas.button(
                    position.rect(NEXT),
                    language.online_popup_text("Next"),
                    false,
                    false,
                );
            }
            if !p.language_menu && p.articles.len() > 1 {
                canvas.button(
                    position.rect(ALTERNATE),
                    language.online_popup_text("Next result"),
                    false,
                    false,
                );
            }
            if !p.language_menu
                && r.service == Service::Wikipedia
                && (!article.languages.is_empty() || r.full_article && p.editions.len() > 1)
            {
                canvas.button(
                    position.rect(LANGUAGES),
                    language.online_popup_text(if r.full_article {
                        "Editions"
                    } else {
                        "Languages"
                    }),
                    false,
                    false,
                );
            }
            if !p.language_menu && r.service == Service::Wikipedia && !r.full_article {
                canvas.button(
                    position.rect(SUBMIT),
                    language.online_popup_text("Full article"),
                    false,
                    false,
                );
            } else if current.is_some_and(|page| page.figure.is_some()) {
                canvas.button(
                    position.rect(SUBMIT),
                    language.online_popup_text("Open image"),
                    false,
                    false,
                );
            }
            return;
        }
        canvas.text(position.rect(TOPIC), &r.text, BODY.lines(2));
        if p.job.is_some() {
            canvas.text(
                position.rect(BODY_RECT),
                language.online_popup_text("Looking up the text…"),
                BODY,
            );
            return;
        }
        if r.service != Service::Wikipedia {
            canvas.button(position.rect(PROVIDER), r.service.name(), false, false);
            canvas.button(
                position.rect(FROM),
                &format!("{} {}", language.online_popup_text("From"), r.from),
                false,
                false,
            );
        } else {
            canvas.button(
                position.rect(PROVIDER),
                language.online_popup_text("Edit topic"),
                false,
                false,
            );
        }
        canvas.button(
            position.rect(TO),
            &format!("{} {}", language.online_popup_text("Language"), r.to),
            false,
            false,
        );
        let hint = if r.service == Service::Wikipedia {
            language.online_disclosure(true, &r.to)
        } else {
            language.online_disclosure(false, r.service.name())
        };
        canvas.text(
            position.rect(Rect::new(108, 733, 1040, 138)),
            p.message
                .as_deref()
                .or(self.notice.as_deref())
                .unwrap_or(&hint),
            BODY.lines(3),
        );
        canvas.button(
            position.rect(p.submit()),
            language.online_popup_text(if r.service == Service::Wikipedia {
                "Search"
            } else {
                "Translate"
            }),
            true,
            false,
        );
    }

    fn draw_wikipedia_picture(
        &self,
        canvas: &mut Canvas,
        article: &Article,
        picture: &Picture,
        index: usize,
        total: usize,
        position: SheetPosition,
    ) {
        canvas.text(position.rect(TOPIC), &article.title, BODY.bold().lines(2));
        draw_picture(canvas, position.rect(GALLERY), picture);
        let filename = picture.name.replace('_', " ");
        let details = if picture.caption.is_empty() {
            format!("Wikimedia · {filename}")
        } else {
            format!("{}\nWikimedia · {filename}", picture.caption)
        };
        canvas.text(position.rect(CAPTION_AREA), &details, CAPTION.lines(4));
        picture_pager(index, total, position).draw(canvas, None);
    }

    fn start_online(&mut self) -> Change {
        let Some(p) = &mut self.online else {
            return Change::None;
        };
        match Job::start(
            &p.request,
            self.lookup_history.online_languages.show_wiki_image,
        ) {
            Ok(job) => {
                p.job = Some(job);
                p.message = None;
            }
            Err(e) => p.message = Some(e.to_string()),
        }
        Change::Partial
    }

    pub(super) fn online_input(&mut self, input: Input) -> Change {
        let position = SheetPosition::new(self.reading_viewport());
        let body = position.rect(BODY_RECT);
        let preferred_languages = self.preferred_wikipedia_languages();
        let Some(p) = &mut self.online else {
            return Change::None;
        };
        if let Input::Tap(x, y) = input {
            if position.rect(CLOSE).contains(x, y) && p.language_menu {
                p.language_menu = false;
                p.edition_menu = false;
                return Change::Partial;
            }
            if position.rect(CLOSE).contains(x, y) || !position.rect(p.sheet()).contains(x, y) {
                self.close_online();
                return Change::Partial;
            }
        }
        if p.job.is_some() {
            return Change::None;
        }
        if p.language_menu {
            if p.request.full_article
                && p.articles
                    .get(p.article)
                    .is_some_and(|article| !article.languages.is_empty())
                && matches!(input, Input::Tap(x, y) if position.rect(LANGUAGE_MODE).contains(x, y))
            {
                p.edition_menu = !p.edition_menu;
                p.language_page = 0;
                return Change::Partial;
            }
            return match input {
                Input::PageBack => p.step_language_page(-1),
                Input::PageForward => p.step_language_page(1),
                Input::Tap(x, y) if position.rect(PREV).contains(x, y) => p.step_language_page(-1),
                Input::Tap(x, y) if position.rect(NEXT).contains(x, y) => p.step_language_page(1),
                Input::Tap(x, y) => {
                    if p.edition_menu {
                        let first = p.language_page * LANGUAGE_PAGE_SIZE;
                        let selected = (first..(first + LANGUAGE_PAGE_SIZE).min(p.editions.len()))
                            .find(|index| {
                                position
                                    .rect(wikipedia_language_option(index - first))
                                    .contains(x, y)
                            });
                        let Some(index) = selected else {
                            return Change::None;
                        };
                        let previous = p.request.to.clone();
                        let Some(language) = p.select_edition(index) else {
                            return Change::None;
                        };
                        if language == previous {
                            return Change::Partial;
                        }
                        match Job::start(
                            &p.request,
                            self.lookup_history.online_languages.show_wiki_image,
                        ) {
                            Ok(job) => {
                                p.job = Some(job);
                                p.message = None;
                            }
                            Err(error) => p.message = Some(error.to_string()),
                        }
                        self.remember_wikipedia_language(&language);
                        return Change::Partial;
                    }
                    let order = p.articles.get(p.article).map_or_else(Vec::new, |article| {
                        wikipedia_language_order(&article.languages, &preferred_languages)
                    });
                    let first = p.language_page * LANGUAGE_PAGE_SIZE;
                    let selected = (first..(first + LANGUAGE_PAGE_SIZE).min(order.len())).find_map(
                        |menu_index| {
                            position
                                .rect(wikipedia_language_option(menu_index - first))
                                .contains(x, y)
                                .then_some(order[menu_index])
                        },
                    );
                    let selected_language = selected
                        .and_then(|index| p.select_language(index).then(|| p.request.to.clone()));
                    if let Some(language) = selected_language {
                        match Job::start(
                            &p.request,
                            self.lookup_history.online_languages.show_wiki_image,
                        ) {
                            Ok(job) => {
                                p.job = Some(job);
                                p.message = None;
                            }
                            Err(error) => p.message = Some(error.to_string()),
                        }
                        self.remember_wikipedia_language(&language);
                        Change::Partial
                    } else {
                        Change::None
                    }
                }
                _ => Change::None,
            };
        }
        if let Some(index) = p.media.current {
            let direction = match input {
                Input::PageForward => Some(PageTurn::Next),
                Input::PageBack => Some(PageTurn::Previous),
                Input::Tap(x, y) => picture_pager(index, p.images().len(), position).hit(x, y),
                _ => None,
            };
            return match direction {
                Some(PageTurn::Next) => p.step_image(1),
                Some(PageTurn::Previous) => p.step_image(-1),
                None => Change::None,
            };
        }
        if !p.articles.is_empty() {
            return match input {
                Input::PageForward => p.step_page(1),
                Input::PageBack => p.step_page(-1),
                Input::Swipe { dx, dy, start_y }
                    if p.request.full_article
                        && dy.abs() > dx.abs()
                        && (body.y as f32..body.bottom() as f32).contains(&start_y) =>
                {
                    p.step_page(if dy < 0.0 { 1 } else { -1 })
                }
                Input::Tap(x, y) if position.rect(NEXT).contains(x, y) => p.step_page(1),
                Input::Tap(x, y) if position.rect(PREV).contains(x, y) => p.step_page(-1),
                Input::Tap(x, y)
                    if position.rect(LANGUAGES).contains(x, y)
                        && p.request.service == Service::Wikipedia
                        && (p.articles[p.article].languages.first().is_some()
                            || p.request.full_article && p.editions.len() > 1) =>
                {
                    p.language_menu = true;
                    p.edition_menu = p.articles[p.article].languages.is_empty();
                    if !p.editions.contains(&p.request.to) {
                        p.editions.push(p.request.to.clone());
                    }
                    p.language_page = 0;
                    Change::Partial
                }
                Input::Tap(x, y) if let Some(index) = p.image_at(position, x, y) => {
                    if p.request.full_article {
                        p.media.show_caption = !p.media.show_caption;
                    } else {
                        p.media.current = Some(index);
                    }
                    Change::Partial
                }
                Input::LongTap(x, y)
                | Input::HoldRelease {
                    start_x: x,
                    start_y: y,
                    ..
                } if p.request.full_article
                    && let Some(index) = p.image_at(position, x, y) =>
                {
                    p.media.current = Some(index);
                    Change::Partial
                }
                Input::Tap(x, y)
                    if position.rect(SUBMIT).contains(x, y)
                        && let Some(figure) = p.pages.current().and_then(|page| page.figure) =>
                {
                    p.media.current = Some(figure.picture);
                    Change::Partial
                }
                Input::Tap(x, y)
                    if position.rect(ALTERNATE).contains(x, y) && p.articles.len() > 1 =>
                {
                    p.article = (p.article + 1) % p.articles.len();
                    p.pages = ArticlePages::default();
                    p.start_media(&self.lookup_history.online_languages);
                    Change::Partial
                }
                Input::Tap(x, y)
                    if position.rect(SUBMIT).contains(x, y)
                        && p.request.service == Service::Wikipedia
                        && !p.request.full_article =>
                {
                    let title = p.articles[p.article].title.clone();
                    p.media.job.take();
                    p.introductions = Some(Introductions {
                        request: p.request.clone(),
                        articles: std::mem::take(&mut p.articles),
                        article: p.article,
                        pages: std::mem::take(&mut p.pages),
                        media: std::mem::take(&mut p.media),
                    });
                    p.request.text = title;
                    p.request.full_article = true;
                    self.start_online()
                }
                _ => Change::None,
            };
        }
        let Input::Tap(x, y) = input else {
            return Change::None;
        };
        if position.rect(p.submit()).contains(x, y) {
            return self.start_online();
        }
        p.message = None;
        if position.rect(TO).contains(x, y) {
            if p.request.service == Service::Wikipedia {
                self.edit_online(Field::To);
            } else {
                self.open_translation_language_picker(LanguageField::Target, Screen::OnlineLookup);
            }
        } else if position.rect(FROM).contains(x, y) && p.request.service != Service::Wikipedia {
            self.open_translation_language_picker(LanguageField::Source, Screen::OnlineLookup);
        } else if position.rect(PROVIDER).contains(x, y) && p.request.service == Service::Wikipedia
        {
            self.edit_online(Field::Topic);
        } else if position.rect(PROVIDER).contains(x, y) {
            let next = if p.request.service == Service::Google {
                Service::MyMemory
            } else {
                Service::Google
            };
            p.request.service = next;
            if let Err(e) = self.update_lookup_history(|h| h.online_languages.translator = next) {
                return self.report(e);
            }
        } else {
            return Change::None;
        }
        Change::Partial
    }

    pub(super) fn poll_online(&mut self, now: Instant) -> Option<Change> {
        let p = self.online.as_mut()?;
        let Some(job) = p.job.as_mut() else {
            return p.poll_media(now);
        };
        if now < job.poll_at {
            return None;
        }
        let reply = job.poll(now)?;
        p.job.take();
        match reply {
            Ok(articles) => {
                p.articles = articles;
                p.article = 0;
                p.pages = ArticlePages::default();
                p.start_media(&self.lookup_history.online_languages);
                let request = p.request.clone();
                if !self.lookup_history.online_languages.forget_queries
                    && let Err(e) = self.update_lookup_history(|h| h.online(request))
                {
                    self.notice = Some(format!("Could not save lookup history: {e}"));
                }
            }
            Err(message) => p.message = Some(message),
        }
        Some(Change::Partial)
    }
}

/// Guess only where orthographic evidence distinguishes a source language;
/// shared scripts without a book-language hint stay with the provider.
fn guess_source_language_from_script(text: &str) -> Option<String> {
    let has = |characters: &str| text.chars().any(|character| characters.contains(character));
    let in_range = |start: u32, end: u32| {
        text.chars().any(|character| {
            character.is_alphabetic() && (start..=end).contains(&u32::from(character))
        })
    };
    if in_range(0x3040, 0x30ff) || in_range(0xff66, 0xff9d) {
        return Some("ja".into());
    }
    if in_range(0x1100, 0x11ff) || in_range(0xac00, 0xd7af) {
        return Some("ko".into());
    }
    // Arabic, Persian, Urdu, and Pashto share most of this script. Prefer
    // distinctive letters; for the common shared subset leave detection to
    // the translation provider instead of sending it as Arabic by default.
    if has("ځڅږښګ") {
        return Some("ps".into());
    }
    if has("ٹڈڑںھہے") {
        return Some("ur".into());
    }
    if in_range(0x0600, 0x06ff) || in_range(0x0750, 0x077f) || in_range(0x08a0, 0x08ff) {
        return None;
    }
    // Hebrew letters are shared with Yiddish. These ligatures are distinctive
    // enough to identify Yiddish; ordinary Hebrew-script text remains
    // ambiguous without a document-language hint.
    if has("װױײ") {
        return Some("yi".into());
    }
    if in_range(0x0590, 0x05ff) {
        return None;
    }
    if in_range(0x0370, 0x03ff) {
        return Some("el".into());
    }
    if in_range(0x0e00, 0x0e7f) {
        return Some("th".into());
    }
    // Devanagari is used by several languages, while Han is shared by
    // Chinese and Japanese. These scripts alone cannot safely choose a source.
    if in_range(0x0900, 0x097f)
        || in_range(0x3400, 0x4dbf)
        || in_range(0x4e00, 0x9fff)
        || in_range(0x20000, 0x323af)
    {
        return None;
    }
    if has("ăđơưĂĐƠƯ") {
        return Some("vi".into());
    }
    // Distinctive Cyrillic letters can identify these languages; ordinary
    // Cyrillic stays ambiguous among Russian, Bulgarian, Serbian, and others.
    if has("їєґЇЄҐ") {
        return Some("uk".into());
    }
    if has("ўЎ") {
        return Some("be".into());
    }
    if has("ћђЋЂ") {
        return Some("sr".into());
    }
    if has("ѓќѕЃЌЅ") {
        return Some("mk".into());
    }
    if has("ёыЁЫ") {
        return Some("ru".into());
    }
    if has("ѝЍ") {
        return Some("bg".into());
    }
    if in_range(0x0400, 0x052f) {
        return None;
    }
    None
}

fn wikipedia_language_option(index: usize) -> Rect {
    let column = index % 2;
    let row = index / 2;
    Rect::new(
        BODY_RECT.x + 16 + column as i32 * 516,
        BODY_RECT.y + 54 + row as i32 * 90,
        500,
        82,
    )
}

fn wikipedia_language_order(links: &[LanguageLink], preferred: &[String]) -> Vec<usize> {
    let mut indices = (0..links.len()).collect::<Vec<_>>();
    indices.sort_by_key(|index| {
        preferred
            .iter()
            .position(|code| code == &links[*index].code)
            .unwrap_or(preferred.len())
    });
    indices
}

fn draw_language_menu(
    canvas: &mut Canvas,
    links: &[LanguageLink],
    order: &[usize],
    page: usize,
    position: SheetPosition,
    title: &str,
) {
    let body = position.rect(BODY_RECT);
    canvas.panel(body, 18, 1, 255);
    canvas.text(
        position.rect(Rect::new(
            BODY_RECT.x + 18,
            BODY_RECT.y + 8,
            BODY_RECT.w - 36,
            42,
        )),
        title,
        BODY.bold(),
    );
    let first = page * LANGUAGE_PAGE_SIZE;
    for (index, link_index) in order
        .iter()
        .skip(first)
        .take(LANGUAGE_PAGE_SIZE)
        .enumerate()
    {
        let Some(link) = links.get(*link_index) else {
            continue;
        };
        let label = match link.name.as_deref() {
            Some(name) if name != link.title => format!("{} · {}\n{}", link.code, name, link.title),
            _ => format!("{}\n{}", link.code, link.title),
        };
        canvas.button(
            position.rect(wikipedia_language_option(index)),
            &label,
            false,
            false,
        );
    }
}

fn draw_edition_menu(
    canvas: &mut Canvas,
    editions: &[String],
    current: &str,
    page: usize,
    position: SheetPosition,
    title: &str,
) {
    let body = position.rect(BODY_RECT);
    canvas.panel(body, 18, 1, 255);
    canvas.text(
        position.rect(Rect::new(BODY_RECT.x + 18, BODY_RECT.y + 8, 560, 42)),
        title,
        BODY.bold(),
    );
    let first = page * LANGUAGE_PAGE_SIZE;
    for (index, code) in editions
        .iter()
        .skip(first)
        .take(LANGUAGE_PAGE_SIZE)
        .enumerate()
    {
        let label = code.to_ascii_uppercase();
        canvas.button(
            position.rect(wikipedia_language_option(index)),
            &label,
            code == current,
            false,
        );
    }
}

fn draw_article_page(
    canvas: &mut Canvas,
    text: &str,
    page: &ArticlePage,
    pictures: &[Picture],
    show_caption: bool,
    position: SheetPosition,
) {
    let Some(figure) = page.figure else {
        canvas.text(
            position.rect(BODY_RECT),
            &text[page.source.clone()],
            BODY.lines(BODY_LINES),
        );
        return;
    };
    canvas.text(
        position.rect(figure.beside),
        text[page.source.start..figure.split].trim_end(),
        BODY.lines(figure.wrapped_lines).break_long_words(),
    );
    canvas.text(
        position.rect(figure.below),
        text[figure.split..page.source.end].trim_end(),
        BODY.lines(BODY_LINES - figure.wrapped_lines)
            .break_long_words(),
    );
    let picture = &pictures[figure.picture];
    let photo = position.rect(figure.photo);
    if show_caption {
        canvas.panel(photo, 12, 2, 255);
        let name = picture.name.replace('_', " ");
        let details = if picture.caption.is_empty() {
            name
        } else {
            format!("{name}\n{}", picture.caption)
        };
        canvas.text(
            photo.inset(10),
            &details,
            CAPTION
                .break_long_words()
                .lines(((figure.photo.h - 20) / 35).max(1) as usize),
        );
    } else {
        draw_picture(canvas, photo, picture);
    }
}

fn picture_pager(index: usize, count: usize, position: SheetPosition) -> Pager {
    Pager {
        bounds: position.rect(IMAGE_PAGER),
        page: index,
        pages: count,
    }
}

fn fitted_picture_size(slot: Rect, picture: &Picture) -> (u32, u32) {
    let ratio = (slot.w as f32 / picture.width as f32)
        .min(slot.h as f32 / picture.height as f32)
        .min(1.5);
    (
        (picture.width as f32 * ratio).round().max(1.0) as u32,
        (picture.height as f32 * ratio).round().max(1.0) as u32,
    )
}

fn draw_picture(canvas: &mut Canvas, slot: Rect, picture: &Picture) {
    let (width, height) = fitted_picture_size(slot, picture);
    let Some(source) =
        image::GrayImage::from_raw(picture.width, picture.height, picture.pixels.clone())
    else {
        return;
    };
    // The shared canvas transfers pixels one-for-one. Give it the fitted
    // raster so thumbnails show the entire subject and center in their slot.
    let fitted = if (width, height) == source.dimensions() {
        source
    } else {
        image::imageops::resize(
            &source,
            width,
            height,
            image::imageops::FilterType::Triangle,
        )
    };
    let frame = Rect::new(
        slot.x + (slot.w - width as i32) / 2,
        slot.y + (slot.h - height as i32) / 2,
        width as i32,
        height as i32,
    );
    canvas.picture(
        frame,
        GrayImage {
            width,
            height,
            pixels: fitted.into_raw(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{Fixture, tap_contents_item};
    use crate::test_fixture;
    use primitive_app::{App, frame};
    use serde_json::json;
    use std::fs;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn wikipedia_save_directory_is_confined_to_documents_and_can_be_cleared() {
        assert_eq!(
            normalize_wikipedia_save_directory("  Articles/Wikipedia  ").unwrap(),
            Some("Articles/Wikipedia".into())
        );
        assert_eq!(normalize_wikipedia_save_directory("").unwrap(), None);
        for invalid in [
            "../outside",
            "Articles/../outside",
            "/absolute/path",
            "C:/outside",
            "Articles\\Wikipedia",
            "Articles//Wikipedia",
            &format!("{}", "a".repeat(256)),
        ] {
            assert!(
                normalize_wikipedia_save_directory(invalid).is_err(),
                "{invalid}"
            );
        }
        let mut legacy: Languages = serde_json::from_str(r#"{"wikipedia":"fr"}"#).unwrap();
        assert_eq!(legacy.wikipedia_save_directory, None);
        legacy.wikipedia_save_directory = Some("../outside".into());
        legacy.normalize();
        assert_eq!(legacy.wikipedia_save_directory, None);
    }

    #[test]
    fn wikipedia_folder_chooser_browses_documents_and_saves_the_chosen_folder() {
        // KOReader picks the saved-article folder with a path chooser; Reader
        // browses the Documents tree, starts at the saved folder, saves the
        // choice relative to Documents and returns to the settings.
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.root.join("Articles/Wiki")).unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
        // No saved folder and no Documents/Wikipedia: the chooser opens at Documents.
        app.choose_wikipedia_directory().unwrap();
        assert_eq!(
            app.wikipedia_folder_picker.as_ref().unwrap().directory,
            PathBuf::new()
        );
        app.browse_wikipedia_directory(PathBuf::from("Articles/Wiki"))
            .unwrap();
        app.use_wikipedia_directory().unwrap();
        assert!(app.wikipedia_folder_picker.is_none());
        assert_eq!(app.screen, Screen::WikipediaSettings);
        assert_eq!(
            app.lookup_history
                .online_languages
                .wikipedia_save_directory
                .as_deref(),
            Some("Articles/Wiki")
        );
        // The chooser reopens at the saved folder, and Documents itself can be chosen.
        app.choose_wikipedia_directory().unwrap();
        assert_eq!(
            app.wikipedia_folder_picker.as_ref().unwrap().directory,
            PathBuf::from("Articles/Wiki")
        );
        app.browse_wikipedia_directory(PathBuf::new()).unwrap();
        app.use_wikipedia_directory().unwrap();
        let reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
        assert_eq!(
            reopened
                .lookup_history
                .online_languages
                .wikipedia_save_directory
                .as_deref(),
            Some(".")
        );
    }

    #[test]
    fn preferred_wikipedia_languages_are_validated_deduplicated_and_persisted() {
        assert_eq!(parse_wikipedia_languages("").unwrap(), Vec::<String>::new());
        assert_eq!(
            parse_wikipedia_languages("vi, fr VI\tde").unwrap(),
            vec!["vi".to_owned(), "fr".into(), "de".into()]
        );
        assert!(parse_wikipedia_languages("en, bad/code").is_err());
        let too_many = (0..33)
            .map(|index| {
                let high = char::from(b'a' + (index / 26) as u8);
                let low = char::from(b'a' + (index % 26) as u8);
                format!("x{high}{low}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        assert!(parse_wikipedia_languages(&too_many).is_err());

        let mut legacy: Languages = serde_json::from_str(r#"{"wikipedia":"fr"}"#).unwrap();
        assert!(legacy.wikipedia_languages.is_empty());
        legacy.wikipedia_languages = vec!["VI".into(), "fr".into(), "vi".into(), "bad/code".into()];
        legacy.normalize();
        assert_eq!(legacy.wikipedia_languages, ["vi".to_owned(), "fr".into()]);

        let fixture = Fixture::new();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font.clone()]).unwrap();
        app.save_wikipedia_languages("vi, fr, de").unwrap();
        assert_eq!(
            app.lookup_history.online_languages.wikipedia_languages,
            ["vi".to_owned(), "fr".into(), "de".into()]
        );
        let reopened = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
        assert_eq!(
            reopened.lookup_history.online_languages.wikipedia_languages,
            ["vi".to_owned(), "fr".into(), "de".into()]
        );
    }

    #[test]
    fn automatic_translation_source_uses_document_script_and_respects_explicit_language() {
        let fixture = Fixture::new();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();

        app.prepare_online_text(false, "こんにちは、海辺へ行きます。")
            .unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.from, "ja");
        app.close_online();

        app.lookup_history.online_languages.source = "fr".into();
        app.prepare_online_text(false, "こんにちは、海辺へ行きます。")
            .unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.from, "fr");
        app.close_online();

        app.lookup_history.online_languages.source = "auto".into();
        app.lookup_history.online_languages.target = "ja".into();
        app.prepare_online_text(false, "こんにちは、海辺へ行きます。")
            .unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.from, "auto");
    }

    #[test]
    fn automatic_translation_source_uses_the_active_book_language_setting() {
        let fixture = Fixture::new();
        let book = fixture.root.join("Language notes.md");
        fs::write(&book, "A short passage with plain Latin letters.").unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
        app.open_path(&book).unwrap();
        app.active
            .as_mut()
            .unwrap()
            .reading
            .config
            .settings
            .typography
            .main = Some(crate::TypographyLocale::parse("vi").unwrap());

        app.prepare_online_text(false, "Plain Latin selection")
            .unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.from, "vi");
    }

    #[test]
    fn wikipedia_auto_edition_uses_book_language_then_script_then_interface_language() {
        assert_eq!(Languages::default().wikipedia, "auto");
        let saved_explicit: Languages = serde_json::from_str(r#"{"wikipedia":"en"}"#).unwrap();
        assert_eq!(saved_explicit.wikipedia, "en");

        let fixture = Fixture::new();
        let book = fixture.root.join("Language notes.md");
        fs::write(&book, "A short passage with plain Latin letters.").unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let mut app = Reader::open(&fixture.root, &fixture.state, vec![font]).unwrap();
        app.open_path(&book).unwrap();
        app.active
            .as_mut()
            .unwrap()
            .reading
            .config
            .settings
            .typography
            .main = Some(crate::TypographyLocale::parse("vi").unwrap());
        app.prepare_online_text(true, "Harbor notes").unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.to, "vi");
        app.edit_online(Field::To);
        assert_eq!(app.editor.string(), "auto");
        assert_eq!(app.online_editor_input(Input::PageBack), Change::Partial);

        app.close_online();
        let reading = &mut app.active.as_mut().unwrap().reading;
        reading.config.settings.typography.main = None;
        reading.probe.main_language = None;
        app.prepare_online_text(true, "こんにちは").unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.to, "ja");

        app.close_online();
        app.controls.interface_language =
            crate::app::interface_language::InterfaceLanguage::Vietnamese;
        app.prepare_online_text(true, "Plain Latin topic").unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.to, "vi");
    }

    #[test]
    fn script_language_guess_is_limited_to_distinctive_scripts() {
        for (text, expected) in [
            ("こんにちは", "ja"),
            ("안녕하세요", "ko"),
            ("สวัสดี", "th"),
            ("đường", "vi"),
            ("поїзд", "uk"),
            ("ўвага", "be"),
            ("ћирилица", "sr"),
            ("ѓеврек", "mk"),
            ("ёж", "ru"),
            ("тѝ", "bg"),
            ("ٹماٹر", "ur"),
            ("ښکلی", "ps"),
            ("װײַס", "yi"),
        ] {
            assert_eq!(
                guess_source_language_from_script(text).as_deref(),
                Some(expected)
            );
        }
        for text in [
            "hello world",
            "Привет",
            "你好",
            "مرحبا",
            "پولیس",
            "ъгъл",
            "שלום",
            "नमस्ते",
            "",
            "12345",
            "١٢٣",
        ] {
            assert_eq!(guess_source_language_from_script(text), None, "{text}");
        }
    }

    #[test]
    fn translate_page_includes_the_visible_cross_part_fb3_note_once() {
        let fixture = Fixture::new();
        let path = fixture.root.join("Quiet.fb3");
        fs::copy(test_fixture("cross-note-quiet.fb3"), &path).unwrap();
        let original = fs::read(&path).unwrap();
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        app.open_path(&path).unwrap();
        app.show(Screen::StyleTweaks);
        tap_contents_item(&mut app, "In-page FB3 footnotes");
        tap_contents_item(&mut app, "On for this book");
        app.show(Screen::Book);
        let reading = &app.active.as_ref().unwrap().reading;
        assert!(reading.probe.foreign_band(reading.page).is_some());
        let position = crate::app::position(reading);
        let visible = reading.visible_text();
        assert!(visible.contains("The quiet dispatch arrived"));
        assert!(visible.contains("Rainfall reached six millimeters overnight"));
        assert_eq!(
            visible
                .matches("Rainfall reached six millimeters overnight")
                .count(),
            1
        );

        // Preparing the panel is local and does not submit a network request.
        app.prepare_online(false, true).unwrap();
        assert_eq!(app.screen, Screen::OnlineLookup);
        assert_eq!(app.online.as_ref().unwrap().request.text, visible.trim());
        assert_eq!(app.current_position(), Some(position));
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn romanization_setting_defaults_off_persists_and_is_used_by_google_requests() {
        let older_preferences: Languages = serde_json::from_value(json!({
            "wikipedia":"en",
            "source":"auto",
            "target":"en",
            "translator":"Google",
            "forget_queries":false
        }))
        .unwrap();
        assert!(!older_preferences.show_romanizations);

        let root = std::env::temp_dir().join(format!(
            "reader-romanization-settings-{}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let state = root.join("library.json");
        let mut app = Reader::open(&root, &state, vec![font.clone()]).unwrap();
        assert!(!app.lookup_history.online_languages.show_romanizations);
        app.show(Screen::TranslationSettings);
        assert!(
            app.top_config_items(super::super::TopGroup::Settings)
                .iter()
                .any(|item| item.title == "Translation settings")
        );
        let items = app.items();
        assert_eq!(items[0].title, "Source language");
        assert_eq!(items[1].title, "Target language");
        assert_eq!(items[2].title, "Show romanizations");
        assert_eq!(
            items[2].detail.as_deref(),
            Some("Show Latin text with Google Translate results")
        );

        let mut canvas =
            Canvas::new(WIDTH, HEIGHT, &[font.to_string_lossy().into_owned()]).unwrap();
        if let Some(dir) = std::env::var_os("PRIMITIVE_READER_LOOKUP_SCREENSHOTS") {
            fs::create_dir_all(&dir).unwrap();
            primitive_app::write_png(
                &std::path::Path::new(&dir).join("translation-settings-romanization-off.png"),
                WIDTH,
                HEIGHT,
                &frame(&app, &mut canvas, false),
            )
            .unwrap();
        }

        app.activate(Action::ToggleRomanizations).unwrap();
        assert!(app.lookup_history.online_languages.show_romanizations);
        let items = app.items();
        assert_eq!(
            items[2].detail.as_deref(),
            Some("Show Latin text with Google Translate results")
        );
        app.prepare_online_text(false, "你好").unwrap();
        assert!(app.online.as_ref().unwrap().request.with_romanization);
        app.online.as_mut().unwrap().articles = vec![crate::online_lookup::Article {
            title: "Translation".into(),
            text: "Good morning".into(),
            languages: Vec::new(),
            source: Some("Καλημέρα".into()),
            romanization: Some("kaliméra".into()),
            thumbnail: None,
        }];
        if let Some(dir) = std::env::var_os("PRIMITIVE_READER_LOOKUP_SCREENSHOTS") {
            fs::create_dir_all(&dir).unwrap();
            primitive_app::write_png(
                &std::path::Path::new(&dir).join("online-romanization-result.png"),
                WIDTH,
                HEIGHT,
                &frame(&app, &mut canvas, false),
            )
            .unwrap();
        }

        let mut reopened = Reader::open(&root, &state, vec![font]).unwrap();
        assert!(reopened.lookup_history.online_languages.show_romanizations);
        reopened.show(Screen::TranslationSettings);
        if let Some(dir) = std::env::var_os("PRIMITIVE_READER_LOOKUP_SCREENSHOTS") {
            fs::create_dir_all(&dir).unwrap();
            primitive_app::write_png(
                &std::path::Path::new(&dir).join("translation-settings-romanization-on.png"),
                WIDTH,
                HEIGHT,
                &frame(&reopened, &mut canvas, false),
            )
            .unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn named_translation_languages_persist_and_reject_identical_source_and_target() {
        let root = std::env::temp_dir().join(format!(
            "reader-translation-language-picker-{}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let state = root.join("library.json");
        let mut app = Reader::open(&root, &state, vec![font.clone()]).unwrap();
        app.show(Screen::TranslationSettings);

        assert_eq!(TRANSLATION_LANGUAGES.len(), 249);
        assert_eq!(
            TRANSLATION_LANGUAGES
                .iter()
                .map(|(code, _)| *code)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            TRANSLATION_LANGUAGES.len()
        );
        assert!(
            TRANSLATION_LANGUAGES
                .iter()
                .all(|(code, name)| language(code) && !name.trim().is_empty())
        );
        assert!(TRANSLATION_LANGUAGES.contains(&("iu-Latn", "Inuktut (Latin)")));
        assert!(TRANSLATION_LANGUAGES.contains(&("ace", "Acehnese")));

        let settings = app.items();
        assert_eq!(settings[0].title, "Source language");
        assert_eq!(settings[0].detail.as_deref(), Some("Auto-detect"));
        assert_eq!(settings[1].title, "Target language");
        assert_eq!(settings[1].detail.as_deref(), Some("English (en)"));

        app.open_translation_language_picker(LanguageField::Source, Screen::TranslationSettings);
        let source_items = app.items();
        assert!(
            source_items
                .iter()
                .any(|item| item.title == "Vietnamese (vi)")
        );
        assert!(
            source_items
                .iter()
                .any(|item| item.title == "✓ Auto-detect")
        );
        app.activate(Action::SetTranslationLanguage(
            LanguageField::Source,
            "vi".into(),
        ))
        .unwrap();
        assert_eq!(app.screen, Screen::TranslationSettings);
        assert_eq!(app.lookup_history.online_languages.source, "vi");

        app.open_translation_language_picker(LanguageField::Target, Screen::TranslationSettings);
        assert!(
            app.set_translation_language(LanguageField::Target, "vi")
                .is_err()
        );
        assert_eq!(app.lookup_history.online_languages.target, "en");
        let target_items = app.items();
        assert!(matches!(
            &target_items
                .iter()
                .find(|item| item.title == "Vietnamese (vi)")
                .unwrap()
                .action,
            Action::Heading
        ));
        app.activate(Action::SetTranslationLanguage(
            LanguageField::Target,
            "de".into(),
        ))
        .unwrap();
        assert_eq!(app.lookup_history.online_languages.target, "de");

        drop(app);
        let reopened = Reader::open(&root, &state, vec![font]).unwrap();
        assert_eq!(reopened.lookup_history.online_languages.source, "vi");
        assert_eq!(reopened.lookup_history.online_languages.target, "de");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn real_input_renders_selection_lookup_pagination_and_restores_offline_history() {
        let root = std::env::temp_dir().join(format!("reader-online-panel-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let book = root.join("Field Notes.md");
        fs::write(&book, "# An afternoon at the shore\n\nWe walked down the stone steps just before noon. The tide had left a dark line along the harbour wall.\n\nAt the lowest step we opened the notebook and recorded the time. A small pool held a broken shell and a piece of sea glass.\n\nAn hour later the dry stones were under water. We marked the new level and followed the path home.").unwrap();
        let font = test_fixture("fonts/NotoSans-Regular.ttf");
        let state = root.join("library.json");
        let mut app = Reader::open(&root, &state, vec![font.clone()]).unwrap();
        app.controls.dictionary_on_single_word = Some(false);
        app.open_path(&book).unwrap();
        let mut canvas =
            Canvas::new(WIDTH, HEIGHT, &[font.to_string_lossy().into_owned()]).unwrap();
        let screenshot = |name: &str, pixels: &[u8]| {
            if let Some(dir) = std::env::var_os("PRIMITIVE_READER_LOOKUP_SCREENSHOTS") {
                fs::create_dir_all(&dir).unwrap();
                primitive_app::write_png(
                    &std::path::Path::new(&dir).join(name),
                    WIDTH,
                    HEIGHT,
                    pixels,
                )
                .unwrap();
            }
        };
        let reading = &app.active.as_ref().unwrap().reading;
        let start = reading.probe.matches("tide").into_iter().next().unwrap();
        let mut end = start.clone();
        end.offset += 4;
        let selection = reading.probe.select_range(&start, &end).unwrap();
        let bounds = reading.highlight_rects(&selection)[0];
        let x = (bounds.x + bounds.width / 2) as f32;
        let y = (bounds.y + bounds.height / 2) as f32;
        app.input(Input::LongTap(x, y));
        assert_eq!(app.selection.as_ref().unwrap().text, "tide");
        screenshot("selection-actions.png", &frame(&app, &mut canvas, false));
        app.selection.as_mut().unwrap().text = "qu’tide,".into();
        let rect = app.selection_button(super::super::selection_popup::SelectionAction::Wikipedia);
        app.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ));
        assert_eq!(app.online.as_ref().unwrap().request.text, "tide");
        assert_eq!(app.selected_passage().unwrap(), "qu’tide,");
        app.selection.as_mut().unwrap().text = "tide".into();
        assert!(app.online.as_ref().unwrap().job.is_none());
        screenshot("online-preview.png", &frame(&app, &mut canvas, false));
        let panel = app.online.as_mut().unwrap();
        let reply = json!({"Ok":[{"title":"Tide","text":("A tide is the regular rise and fall of the sea. The height and timing vary from one coast to another. People who use a harbour record these changes against a fixed point on shore.\n\nA tide table lists predicted high and low waters. Observations in a field notebook can be compared across successive days.\n\n".to_owned() + &"Notes from a harbour can be arranged by date and water level. ".repeat(25))},{"title":"Tidal range","text":"The difference between high and low water."}]});
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            r#"cat >/dev/null && printf '%s' "$1""#,
            "lookup-fixture",
            &reply.to_string(),
        ]);
        panel.job = Some(Job::spawn(cmd, &panel.request).unwrap());
        let deadline = Instant::now() + Duration::from_secs(4);
        while app.online.as_ref().unwrap().job.is_some() {
            assert!(Instant::now() < deadline);
            app.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(10));
        }
        screenshot("online-result.png", &frame(&app, &mut canvas, false));
        assert!(app.online.as_ref().unwrap().page_count() > 1);
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().pages.index.get(), 1);
        let next = Input::Tap((ALTERNATE.x + 60) as f32, (ALTERNATE.y + 50) as f32);
        app.input(next);
        assert_eq!(app.online.as_ref().unwrap().article, 1);
        assert_eq!(app.online.as_ref().unwrap().pages.index.get(), 0);
        app.input(Input::Tap((CLOSE.x + 50) as f32, (CLOSE.y + 50) as f32));
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.selection.as_ref().unwrap().text, "tide");
        let mut reopened = Reader::open(&root, &state, vec![font]).unwrap();
        assert_eq!(reopened.lookup_history.online.last().unwrap().text, "tide");
        reopened.show(Screen::OnlineHistory);
        reopened.activate(Action::RepeatOnline(0)).unwrap();
        assert!(reopened.online.as_ref().unwrap().job.is_none());
        reopened.close_online();
        reopened.activate(Action::ToggleOnlineHistory).unwrap();
        reopened.show(Screen::ClearOnlineHistory);
        reopened.input(Input::PageBack);
        assert_eq!(reopened.lookup_history.online.len(), 1);
        reopened.show(Screen::ClearOnlineHistory);
        reopened.input(Input::Tap(800.0, 961.0));
        assert!(reopened.lookup_history.online.is_empty());
        assert!(reopened.lookup_history.online_languages.forget_queries);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod wikipedia_image_tests {
    use super::*;
    use crate::app::tests::{Fixture, capture_test_screen};
    use primitive_app::{App, frame};
    use std::process::Command;
    use std::time::Duration;

    const EXTRACT: &str = include_str!("../../tests/fixtures/wikipedia-full-article-extract.txt");

    fn tap(reader: &mut Reader, rect: Rect) -> Change {
        reader.input(Input::Tap(
            (rect.x + rect.w / 2) as f32,
            (rect.y + rect.h / 2) as f32,
        ))
    }

    fn drawing(second: bool) -> Picture {
        let (width, height) = (416_i32, 260_i32);
        let pixels = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    let horizon = 143;
                    if second && (50..360).contains(&x) && (118..145).contains(&y) {
                        return 40;
                    }
                    if (113..305).contains(&x)
                        && (174..191).contains(&y)
                        && x > 113 + (y - 174) * 3
                        && x < 305 - (y - 174) * 2
                    {
                        return 26;
                    }
                    if (192..197).contains(&x) && (54..174).contains(&y) {
                        return 48;
                    }
                    if (59..160).contains(&y) && (199..235).contains(&x) && x - 199 < (y - 59) / 3 {
                        return 247;
                    }
                    if y > horizon {
                        if (y / 9 + x / 65) % 5 == 0 {
                            205
                        } else {
                            146 + (y - horizon) as u8 / 3
                        }
                    } else if ((x - 310).pow(2) as u32 + (y - 69).pow(2) as u32) < 650 {
                        234
                    } else {
                        188 + y as u8 / 4
                    }
                })
            })
            .collect();
        Picture {
            width: width as u32,
            height: height as u32,
            pixels,
            caption: if second {
                "The jetty at the edge of the channel."
            } else {
                "A sailing boat entering the harbor at dusk."
            }
            .into(),
            name: if second { "Jetty.png" } else { "Harbor.png" }.into(),
        }
    }

    fn canvases() -> (Vec<std::path::PathBuf>, Canvas) {
        let fonts = vec![
            crate::test_fixture("fonts/NotoSans-Regular.ttf"),
            crate::test_fixture("fonts/NotoSans-Bold.ttf"),
        ];
        let paths: Vec<_> = fonts.iter().map(|p| p.display().to_string()).collect();
        let canvas = Canvas::new(WIDTH, HEIGHT, &paths).unwrap();
        (fonts, canvas)
    }

    fn ready(app: &mut Reader) {
        app.prepare_online_text(true, "Harbor navigation").unwrap();
        let panel = app.online.as_mut().unwrap();
        panel.articles.push(Article {
            title: "Harbor navigation".into(),
            text: "A nautical chart identifies navigable water, obstructions, and the channels used to enter a harbor. Captains use marks on shore with tide tables to estimate their position. ".repeat(20),
            languages: Vec::new(),
            source: None,
            romanization: None,
            thumbnail: None,
        });
    }

    #[test]
    fn wikipedia_language_picker_prioritizes_user_editions_without_reordering_the_rest() {
        let links = ["de", "en", "fr", "vi"]
            .into_iter()
            .map(|code| LanguageLink {
                code: code.into(),
                name: None,
                title: format!("Article {code}"),
            })
            .collect::<Vec<_>>();
        let preferred = vec!["vi".to_owned(), "fr".to_owned()];
        let ordered = wikipedia_language_order(&links, &preferred)
            .into_iter()
            .map(|index| links[index].code.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ordered, ["vi", "fr", "de", "en"]);
    }

    #[test]
    fn wikipedia_language_picker_pages_links_and_starts_the_selected_article() {
        let fixture = crate::app::tests::Fixture::new();
        let mut app = Reader::open(
            &fixture.root,
            &fixture.state,
            vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
        )
        .unwrap();
        app.open_path(&fixture.book).unwrap();
        app.prepare_online_text(true, "Harbor").unwrap();
        app.online.as_mut().unwrap().articles.push(Article {
            title: "Harbor".into(),
            text: "A sheltered place for boats.".into(),
            languages: (0..12)
                .map(|index| {
                    let high = char::from(b'a' + (index / 26) as u8);
                    let low = char::from(b'a' + (index % 26) as u8);
                    LanguageLink {
                        code: format!("x{high}{low}"),
                        name: Some(format!("Language {index}")),
                        title: format!("Port {index}"),
                    }
                })
                .collect(),
            source: None,
            romanization: None,
            thumbnail: None,
        });
        let position = SheetPosition::new(app.reading_viewport());
        let language_button = position.rect(LANGUAGES);
        assert_eq!(
            app.online_input(Input::Tap(
                (language_button.x + language_button.w / 2) as f32,
                (language_button.y + language_button.h / 2) as f32,
            )),
            Change::Partial
        );
        assert!(app.online.as_ref().unwrap().language_menu);
        assert_eq!(app.online.as_ref().unwrap().language_page_count(), 2);
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().language_page, 1);
        assert_eq!(app.input(Input::PageForward), Change::None);

        let option = position.rect(wikipedia_language_option(0));
        assert_eq!(
            app.online_input(Input::Tap(
                (option.x + option.w / 2) as f32,
                (option.y + option.h / 2) as f32,
            )),
            Change::Partial
        );
        let panel = app.online.as_ref().unwrap();
        assert_eq!(panel.request.to, "xak");
        assert_eq!(panel.request.text, "Port 10");
        assert!(panel.request.full_article);
        assert!(panel.articles.is_empty());
        assert!(panel.job.is_some());
        assert!(panel.introductions.is_some());
        let id = app.open_book_id().unwrap();
        assert_eq!(
            app.library.state(id).unwrap().wikipedia_language.as_deref(),
            Some("xak")
        );

        app.close_online();
        let panel = app.online.as_ref().unwrap();
        assert_eq!(panel.request.text, "Harbor");
        assert_eq!(panel.articles[0].title, "Harbor");
        assert!(panel.introductions.is_none());
        app.close_online();
        app.prepare_online_text(true, "Harbor guide").unwrap();
        assert_eq!(app.online.as_ref().unwrap().request.to, "xak");
    }

    fn full_article(app: &mut Reader) {
        ready(app);
        let panel = app.online.as_mut().unwrap();
        panel.request.full_article = true;
        panel.articles[0].text = EXTRACT.into();
    }

    fn reply_images(app: &mut Reader, root: &std::path::Path, images: Vec<Picture>) {
        let reply = root.join("authored-picture-reply.json");
        std::fs::write(
            &reply,
            serde_json::to_vec(&Ok::<_, String>(images)).unwrap(),
        )
        .unwrap();
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "read -r line; exec cat \"$1\"", "fixture"])
            .arg(&reply);
        app.online.as_mut().unwrap().media.job =
            Some(ImageJob::fixture(command, Duration::from_secs(3)).unwrap());
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.online.as_ref().unwrap().media.job.is_some() {
            assert!(
                Instant::now() < deadline,
                "Authored image worker did not reply"
            );
            let _ = app.poll_online(Instant::now());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn wikipedia_media_settings_default_on_gate_the_second_switch_and_survive_reopen() {
        let fixture = Fixture::new();
        let (fonts, mut canvas) = canvases();
        let previous: Languages = serde_json::from_str(r#"{"wikipedia":"en"}"#).unwrap();
        assert!(previous.show_wiki_image && previous.show_wiki_more);
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.show(Screen::WikipediaSettings);
        capture_test_screen(&app, &fonts, "READER_WIKI_IMAGE_SETTINGS", false);
        // The image switches follow the language and folder rows; take their rows
        // from the list geometry.
        let image_row = app
            .items()
            .iter()
            .position(|item| matches!(item.action, Action::ToggleWikipediaImage))
            .unwrap();
        let row0 = app.list_geometry().row(image_row);
        let row1 = app.list_geometry().row(image_row + 1);
        for row in [row0, row1] {
            let screen = frame(&app, &mut canvas, false);
            assert!(canvas.press_at(200.0, (row.y + 45) as f32));
            let pressed = frame(&app, &mut canvas, false);
            assert!(screen.iter().zip(&pressed).enumerate().any(|(i, (a, b))| {
                a != b && row.contains((i as u32 % WIDTH) as f32, (i as u32 / WIDTH) as f32)
            }));
            canvas.begin();
        }
        assert_eq!(tap(&mut app, row1), Change::Partial);
        assert!(!app.lookup_history.online_languages.show_wiki_more);
        assert_eq!(tap(&mut app, row0), Change::Partial);
        assert!(matches!(app.items()[image_row + 1].action, Action::Heading));
        app.activate(Action::ToggleWikipediaMoreImages).unwrap();
        assert!(!app.lookup_history.online_languages.show_wiki_more);
        drop(app);
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        let prefs = &app.lookup_history.online_languages;
        assert!(!prefs.show_wiki_image && !prefs.show_wiki_more);
        app.activate(Action::ToggleWikipediaImage).unwrap();
        assert!(app.lookup_history.online_languages.show_wiki_image);
        assert!(!app.lookup_history.online_languages.show_wiki_more);
    }

    #[test]
    fn wikipedia_media_keeps_text_pages_clicks_through_images_and_restores_the_reading_location() {
        let fixture = Fixture::new();
        let (fonts, mut canvas) = canvases();
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let before = app.current_history_location();
        ready(&mut app);
        frame(&app, &mut canvas, false);
        assert_eq!(tap(&mut app, NEXT), Change::Partial);
        let pages = app.online.as_ref().unwrap().page_count();
        reply_images(&mut app, &fixture.root, vec![drawing(false)]);
        assert_eq!(app.online.as_ref().unwrap().images().len(), 1);
        let pixels = frame(&app, &mut canvas, false);
        let subject = Rect::new(THUMB.x + 12, THUMB.y + 12, 130, THUMB.h - 24);
        let ink = (subject.y..subject.bottom())
            .flat_map(|y| {
                (subject.x..subject.right()).map(move |x| y as usize * WIDTH as usize + x as usize)
            })
            .filter(|&offset| pixels[offset] < 65)
            .count();
        assert!(
            ink > 20,
            "The thumbnail did not include its dark sailboat hull"
        );
        capture_test_screen(&app, &fonts, "READER_WIKI_RESULT_IMAGE", false);
        assert_eq!(app.online.as_ref().unwrap().page_count(), pages);
        assert_eq!(app.online.as_ref().unwrap().pages.index.get(), 1);

        assert_eq!(tap(&mut app, THUMB), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(0));
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().pages.index.get(), 1);
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location(), before);
    }

    #[test]
    fn online_full_article_figures_flow_in_screen_page_order_and_preserve_the_source_anchor() {
        let fixture = Fixture::new();
        let (fonts, mut canvas) = canvases();
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts.clone()).unwrap();
        app.open_path(&fixture.book).unwrap();
        let origin = app.current_history_location();
        full_article(&mut app);
        frame(&app, &mut canvas, false);
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        let before = app.online.as_ref().unwrap().pages.current().unwrap().source;
        let mut signal = drawing(false);
        signal.name = "Signal.png".into();
        signal.caption = "Signal flag in the gallery.".into();
        reply_images(
            &mut app,
            &fixture.root,
            vec![drawing(false), drawing(true), signal],
        );
        frame(&app, &mut canvas, false);
        {
            let panel = app.online.as_ref().unwrap();
            assert!(
                panel
                    .pages
                    .current()
                    .unwrap()
                    .source
                    .contains(&before.start)
            );
            let frames = panel.pages.frames.borrow();
            assert!(frames.len() > 3);
            assert_eq!(
                frames
                    .iter()
                    .map(|page| &EXTRACT[page.source.clone()])
                    .collect::<String>(),
                EXTRACT
            );
            for (index, page) in frames.iter().enumerate() {
                if index < 3 {
                    let figure = page.figure.unwrap();
                    assert_eq!(figure.picture, index);
                    assert_eq!(figure.photo.y, BODY_RECT.y);
                    assert_eq!(figure.photo.right(), BODY_RECT.right());
                    assert!(figure.beside.right() < figure.photo.x);
                    assert!(figure.below.y > figure.photo.bottom());
                    assert!(page.source.start < figure.split && figure.split < page.source.end);
                } else {
                    assert!(page.figure.is_none());
                }
            }
            assert_eq!(
                panel
                    .images()
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>(),
                ["Harbor.png", "Jetty.png", "Signal.png"]
            );
        }

        while app.input(Input::PageBack) == Change::Partial {}
        let first = app.online.as_ref().unwrap().pages.current().unwrap();
        let photo = first.figure.unwrap().photo;
        let image_pixels = frame(&app, &mut canvas, false);
        let dark_pixels = frame(&app, &mut canvas, true);
        let center = ((photo.y + photo.h / 2) * WIDTH as i32 + photo.x + photo.w / 2) as usize;
        assert_eq!(image_pixels[center], dark_pixels[center]);
        capture_test_screen(&app, &fonts, "READER_WIKI_INLINE_LIGHT", false);
        assert_eq!(tap(&mut app, photo), Change::Partial);
        assert!(app.online.as_ref().unwrap().media.show_caption);
        let caption_pixels = frame(&app, &mut canvas, false);
        assert!(image_pixels.iter().zip(&caption_pixels).enumerate().all(
            |(index, (before, after))| {
                before == after
                    || photo.contains(
                        (index % WIDTH as usize) as f32,
                        (index / WIDTH as usize) as f32,
                    )
            }
        ));
        capture_test_screen(&app, &fonts, "READER_WIKI_INLINE_CAPTION", false);
        assert_eq!(
            app.online.as_ref().unwrap().pages.current().unwrap().source,
            first.source
        );
        assert_eq!(
            app.input(Input::LongTap((photo.x + 60) as f32, (photo.y + 60) as f32)),
            Change::Partial
        );
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(0));
        capture_test_screen(&app, &fonts, "READER_WIKI_FULL_IMAGE", false);
        let next = picture_pager(0, 2, SheetPosition::default())
            .button(PageTurn::Next)
            .unwrap();
        assert_eq!(tap(&mut app, next), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(1));
        capture_test_screen(&app, &fonts, "READER_WIKI_FULL_IMAGE_DARK", true);
        assert_eq!(app.input(Input::PageBack), Change::Partial);
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert!(app.online.as_ref().unwrap().media.show_caption);
        assert_eq!(
            app.online.as_ref().unwrap().pages.current().unwrap().source,
            first.source
        );
        assert_eq!(
            app.input(Input::Swipe {
                dx: 5.0,
                dy: -400.0,
                start_y: 845.0
            }),
            Change::Partial
        );
        let panel = app.online.as_ref().unwrap();
        assert!(!panel.media.show_caption);
        assert_eq!(panel.pages.current().unwrap().figure.unwrap().picture, 1);
        capture_test_screen(&app, &fonts, "READER_WIKI_INLINE_DARK", true);
        assert_eq!(tap(&mut app, SUBMIT), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(1));
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert_eq!(app.screen, Screen::Book);
        assert_eq!(app.current_history_location(), origin);
    }

    #[test]
    fn wikipedia_media_timeout_and_sleep_leave_already_received_text_available() {
        let fixture = Fixture::new();
        let (fonts, mut canvas) = canvases();
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        full_article(&mut app);
        assert_eq!(
            frame(&app, &mut canvas, false).len(),
            (WIDTH * HEIGHT) as usize
        );
        assert_eq!(app.input(Input::PageForward), Change::Partial);
        let plain_pixels = frame(&app, &mut canvas, false);
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "read -r line; exec sleep 30"]);
        app.online.as_mut().unwrap().media.job =
            Some(ImageJob::fixture(command, Duration::from_millis(20)).unwrap());
        let now = Instant::now() + Duration::from_secs(1);
        assert_eq!(app.poll_online(now), Some(Change::None));
        let panel = app.online.as_ref().unwrap();
        assert!(panel.media.job.is_none());
        assert!(panel.images().is_empty());
        assert_eq!(panel.articles[0].text, EXTRACT);
        assert_eq!(frame(&app, &mut canvas, false), plain_pixels);
        reply_images(&mut app, &fixture.root, Vec::new());
        assert_eq!(frame(&app, &mut canvas, false), plain_pixels);

        let mut command = Command::new("/bin/sh");
        command.args(["-c", "read -r line; exec sleep 30"]);
        app.online.as_mut().unwrap().media.job =
            Some(ImageJob::fixture(command, Duration::from_secs(3)).unwrap());
        app.input(Input::Sleep);
        let panel = app.online.as_ref().unwrap();
        assert!(panel.media.job.is_none());
        assert_eq!(panel.articles[0].text, EXTRACT);
        assert_eq!(frame(&app, &mut canvas, false), plain_pixels);
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "read -r line; exec sleep 30"]);
        app.online.as_mut().unwrap().media.job =
            Some(ImageJob::fixture(command, Duration::from_secs(3)).unwrap());
        assert_eq!(tap(&mut app, CLOSE), Change::Partial);
        assert!(app.online.is_none());
        assert_eq!(
            app.poll_online(Instant::now() + Duration::from_secs(10)),
            None
        );
        assert_eq!(app.screen, Screen::Book);
    }

    #[test]
    fn selection_viewport_wikipedia_figure_captions_and_gallery_share_painted_coordinates() {
        use crate::app::selection_viewport_tests::adopt;
        use crate::session::ReadingViewport;

        let fixture = Fixture::new();
        let (fonts, _) = canvases();
        let mut app = Reader::open(&fixture.root, &fixture.state, fonts).unwrap();
        app.open_path(&fixture.book).unwrap();
        let viewport = ReadingViewport::LANDSCAPE;
        let mut canvas = adopt(&mut app, viewport, 2);
        let origin = app.current_history_location();
        full_article(&mut app);
        reply_images(&mut app, &fixture.root, vec![drawing(false), drawing(true)]);
        let picture_frame = frame(&app, &mut canvas, false);
        let position = SheetPosition::new(viewport);
        let figure = app
            .online
            .as_ref()
            .unwrap()
            .pages
            .current()
            .unwrap()
            .figure
            .unwrap();
        let visible = position.rect(figure.photo);
        let (x, y) = (
            (visible.x + visible.w / 2) as f32,
            (visible.y + visible.h / 2) as f32,
        );
        assert_eq!(tap(&mut app, visible), Change::Partial);
        assert!(app.online.as_ref().unwrap().media.show_caption);
        assert!(frame(&app, &mut canvas, false) != picture_frame);
        assert_eq!(app.input(Input::LongTap(x, y)), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(0));
        let next = picture_pager(0, 2, position)
            .button(PageTurn::Next)
            .unwrap();
        assert_eq!(tap(&mut app, next), Change::Partial);
        assert_eq!(app.online.as_ref().unwrap().media.current, Some(1));
        let close = position.rect(CLOSE);
        assert_eq!(tap(&mut app, close), Change::Partial);
        assert!(app.online.as_ref().unwrap().media.current.is_none());
        assert_eq!(tap(&mut app, close), Change::Partial);
        assert_eq!(app.current_history_location(), origin);
    }
}

#[cfg(test)]
#[test]
fn selection_viewport_translate_keeps_request_result_pager_and_return_inside_landscape() {
    use crate::app::selection_popup::SelectionAction;
    use crate::app::selection_viewport_tests::{adopt, capture, key, press, tap};
    use crate::app::tests::Fixture;
    use crate::epub::Book;
    use crate::session::ReadingViewport;
    use primitive_app::App;
    use primitive_ui::Key;

    let fixture = Fixture::new();
    let mut app = Reader::open(
        &fixture.root,
        &fixture.state,
        vec![crate::test_fixture("fonts/NotoSans-Regular.ttf")],
    )
    .unwrap();
    app.controls.dictionary_on_single_word = Some(false);
    app.open_path(&fixture.book).unwrap();
    let source = &app.active.as_ref().unwrap().reading.probe.chapter;
    app.follow(Book::resolve_link(source, "dusk.xhtml#door").unwrap())
        .unwrap();
    let viewport = ReadingViewport::LANDSCAPE;
    let mut canvas = adopt(&mut app, viewport, 2);
    let original = app.current_history_location();
    let reading = &app.active.as_ref().unwrap().reading;
    let start = reading.probe.matches("harbor").into_iter().next().unwrap();
    let mut end = start.clone();
    end.offset += "harbor".len();
    let selected = reading.probe.select_range(&start, &end).unwrap();
    let word = reading.highlight_rects(&selected)[0];
    assert_eq!(
        app.input(Input::LongTap(
            (word.x + word.width / 2) as f32,
            (word.y + word.height / 2) as f32
        )),
        Change::Partial
    );
    assert_eq!(app.selected_passage().unwrap(), "harbor");
    let translate = app.selection_button(SelectionAction::Translate);
    tap(&mut app, translate);
    assert_eq!(app.screen, Screen::OnlineLookup);
    let position = SheetPosition::new(viewport);
    let close = position.rect(CLOSE);
    let language = position.rect(TO);
    assert!(close.x + close.w / 2 > WIDTH as i32);
    press(&app, &mut canvas, close, false);
    assert!(app.online.as_ref().unwrap().job.is_none());
    tap(&mut app, language);
    // The target field opens the language list, as KOReader's translator does.
    assert_eq!(app.screen, Screen::TranslationSettings);
    let french = app
        .items()
        .into_iter()
        .find(|item| item.title.contains("French (fr)"))
        .expect("French in the language list");
    app.activate(french.action).unwrap();
    assert_eq!(app.screen, Screen::OnlineLookup);
    assert_eq!(app.online.as_ref().unwrap().request.to, "fr");

    // Inject a provider response so the controller and renderer run offline.
    app.online.as_mut().unwrap().articles = vec![Article {
        title: "Translation".into(),
        text: "Port. Abri naturel ou aménagé où les navires peuvent accoster. Les cartes nautiques indiquent la profondeur et les repères à suivre pour entrer dans le port. ".repeat(20),
        languages: Vec::new(),
        source: Some("harbor".into()),
        romanization: None,
        thumbnail: None,
    }];
    let next = position.rect(NEXT);
    let (_, height) = viewport.dimensions();
    assert!(next.bottom() < height as i32 && NEXT.bottom() > height as i32);
    press(&app, &mut canvas, next, false);
    capture(&app, &mut canvas, "landscape-translation-result.png", false);
    tap(&mut app, next);
    assert_eq!(app.online.as_ref().unwrap().pages.index.get(), 1);
    tap(&mut app, close);
    assert_eq!(app.screen, Screen::Book);
    assert_eq!(app.current_history_location(), original);
    assert_eq!(app.selected_passage().unwrap(), "harbor");
}
