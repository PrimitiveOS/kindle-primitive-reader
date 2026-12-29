//! KOReader's bottom-menu holds (`configdialog.lua`, `optionsutil.lua`): hold an option's name to see its help with its
//! current and default values; hold a value to make it the default for new books. The default value is framed.
//!
//! A value's default-template fields come from what the value changes: every plain value of a row is turned into the
//! saved new-book template (text preferences or fixed-page defaults), and the fields that differ between the row's
//! values are the ones that row governs. Saving a default writes only those fields.
use primitive_app::{Change, HEIGHT, WIDTH};
use primitive_ui::{BODY, Canvas, Input, Rect, Sheet, SheetAction, TextStyle};
use serde_json::{Map, Value};

use super::bottom_config::{Choice, ConfigRow};
use crate::Settings;
use crate::app::interface_language::InterfaceLanguage;
use crate::app::{Action, Reader, Result};
use crate::document_defaults::{self, FixedDefaults};
use crate::library::BookPreferences;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) enum DefaultKind {
    Reflow,
    Fixed,
}

/// The template fields one bottom-menu value sets.
#[derive(Clone, Debug)]
pub(in crate::app) struct DefaultPatch {
    pub(in crate::app) kind: DefaultKind,
    pub(in crate::app) values: Map<String, Value>,
}

/// What holding an option name shows (`optionsutil.showValues`).
#[derive(Clone, Debug)]
pub(in crate::app) struct OptionInfo {
    pub(in crate::app) title: String,
    pub(in crate::app) english: String,
    pub(in crate::app) current: Option<String>,
    pub(in crate::app) default: Option<String>,
    /// Facts read when the box opens, such as the reading font's weights.
    pub(in crate::app) extra: Option<String>,
}

/// "Set default … to …?" for a held value.
#[derive(Clone, Debug)]
pub(in crate::app) struct DefaultPrompt {
    pub(in crate::app) option: String,
    pub(in crate::app) value: String,
    pub(in crate::app) patch: DefaultPatch,
}

const INFO_WIDTH: i32 = 940;
const INFO_HEIGHT: i32 = 700;
const INFO: Rect = Rect::new(
    (WIDTH as i32 - INFO_WIDTH) / 2,
    (HEIGHT as i32 - INFO_HEIGHT) / 2,
    INFO_WIDTH,
    INFO_HEIGHT,
);
const INFO_TITLE: Rect = Rect::new(INFO.x + 48, INFO.y + 38, INFO.w - 96, 74);
const INFO_HELP: Rect = Rect::new(INFO.x + 48, INFO.y + 128, INFO.w - 96, 270);
const INFO_CURRENT: Rect = Rect::new(INFO.x + 48, INFO.y + 410, INFO.w - 96, 60);
const INFO_DEFAULT: Rect = Rect::new(INFO.x + 48, INFO.y + 476, INFO.w - 96, 60);
const INFO_DONE: Rect = Rect::new(INFO.x + INFO.w - 328, INFO.y + 560, 280, 100);

fn to_map<T: serde::Serialize>(value: &T) -> Option<Map<String, Value>> {
    match serde_json::to_value(value).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// The option name of a row label: "Line spacing", not "Fine · 110%".
pub(in crate::app) fn option_name(label: &str) -> &str {
    label.split(" · ").next().unwrap_or(label)
}

/// A fine-tune row ("Fine · 110%", "Fine tune · +0.50") belongs to the option above it.
pub(in crate::app) fn continues_option(english: &str) -> bool {
    matches!(option_name(english), "Fine" | "Fine tune")
}

impl OptionInfo {
    /// `option` is the translated and English name of the option this row belongs to.
    pub(super) fn for_row(row: &ConfigRow, option: &(String, String)) -> Self {
        let title = row.label.as_str();
        let selected = row
            .choices
            .iter()
            .filter(|choice| choice.selected && choice.option)
            .map(|choice| choice.title.as_str())
            .collect::<Vec<_>>();
        let current = if selected.is_empty() {
            title.split_once(" · ").map(|(_, value)| value.to_owned())
        } else {
            Some(selected.join(", "))
        };
        let (title, english) = if continues_option(&row.english) || row.label.is_empty() {
            option.clone()
        } else {
            (
                option_name(title).to_owned(),
                option_name(&row.english).to_owned(),
            )
        };
        Self {
            title,
            english,
            current,
            default: row
                .choices
                .iter()
                .find(|choice| choice.default)
                .map(|choice| choice.title.clone()),
            extra: None,
        }
    }
}

/// KOReader's weight-class names (`creoptions.lua`): "Medium (500)", or the number alone between classes.
pub(in crate::app) fn weight_class_label(language: InterfaceLanguage, weight: u16) -> String {
    const NAMES: [&str; 9] = [
        "Thin",
        "Extra-light",
        "Light",
        "Regular",
        "Medium",
        "Semi-bold",
        "Bold",
        "Extra-bold",
        "Black",
    ];
    if weight % 100 == 0 && (100..=900).contains(&weight) {
        let name = language.option_defaults_text(NAMES[usize::from(weight / 100 - 1)]);
        format!("{name} ({weight})")
    } else {
        weight.to_string()
    }
}

/// The reading font's family and the weight classes its faces in the font list provide.
fn reading_font_weights(paths: &[std::path::PathBuf]) -> Option<(String, Vec<u16>)> {
    use skrifa::raw::TableProvider;
    use skrifa::{FontRef, MetadataProvider, Tag, string::StringId};
    let face_info = |path: &std::path::Path| -> Option<(String, Vec<u16>)> {
        let bytes = std::fs::read(path).ok()?;
        let face = FontRef::from_index(&bytes, 0).ok()?;
        let family = face
            .localized_strings(StringId::TYPOGRAPHIC_FAMILY_NAME)
            .english_or_first()
            .or_else(|| {
                face.localized_strings(StringId::FAMILY_NAME)
                    .english_or_first()
            })?
            .to_string();
        // A variable font offers every weight its axis covers; name its ends.
        if let Some(axis) = face
            .axes()
            .iter()
            .find(|axis| axis.tag() == Tag::new(b"wght"))
        {
            return Some((
                family,
                vec![axis.min_value() as u16, axis.max_value() as u16],
            ));
        }
        let weight = face.os2().ok().map_or(400, |os2| os2.us_weight_class());
        Some((family, vec![weight]))
    };
    let (family, mut weights) = face_info(paths.first()?)?;
    for path in &paths[1..] {
        if let Some((other, more)) = face_info(path)
            && other == family
        {
            weights.extend(more);
        }
    }
    weights.sort_unstable();
    weights.dedup();
    Some((family, weights))
}

impl Reader {
    /// The new-book template fields a plain value would give, or None for steps, links and values that are not
    /// saved per book (zoom targets keep "Save page settings" in Document defaults).
    fn choice_fields(&self, choice: &Choice) -> Option<(DefaultKind, Map<String, Value>)> {
        if !choice.option {
            return None;
        }
        if let Some(active) = &self.active {
            let settings = active.reading.config.settings;
            let prefs = match &choice.action {
                Action::Text(new) => self.text_preferences_for(*new).ok()?,
                Action::ApplyLogicalFont(_, size) => self
                    .text_preferences_for(Settings {
                        logical_font_size: Some(*size),
                        ..settings
                    })
                    .ok()?,
                Action::FacingPages(facing_pages) => BookPreferences {
                    facing_pages: *facing_pages,
                    ..self.text_preferences_for(settings).ok()?
                },
                Action::ReadingMode(scroll) => BookPreferences {
                    scroll: *scroll,
                    ..self.text_preferences_for(settings).ok()?
                },
                _ => return None,
            };
            return Some((DefaultKind::Reflow, to_map(&prefs)?));
        }
        let fixed = self.fixed.as_ref()?;
        let mut view = fixed.reading.preferences();
        match choice.action {
            Action::SetFixedRotation(turns) => view.turns = turns,
            Action::FixedScroll(continuous) => view.continuous = continuous,
            Action::FixedGap(gap) => view.continuous_gap = gap,
            Action::ComicSpread(spread) => view.spread = spread,
            Action::SetFixedPageOverlap(enabled, style) => {
                view.page_overlap_enabled = enabled;
                view.page_overlap_style = Some(style);
            }
            Action::FixedDither(dither) => view.dither = dither,
            Action::ScanContrast(higher) => view.scan_contrast = higher,
            Action::ScanGamma(tenths) => view.scan_gamma_tenths = Some(tenths),
            Action::ForceOcr(force) => view.force_ocr = force,
            Action::StraightenScan(limit) => view.straighten_limit = limit,
            Action::Dewatermark(enabled) => view.dewatermark = enabled,
            // Both direction values toggle; the unselected one is the other direction.
            Action::ReversePageDirection if !choice.selected => {
                view.right_to_left = !view.right_to_left;
            }
            Action::ReversePageDirection => {}
            _ => return None,
        }
        Some((DefaultKind::Fixed, to_map(&FixedDefaults::from_view(view))?))
    }

    /// The template fields the open book would get as a new book.
    fn default_fields(&self, kind: DefaultKind) -> Option<Map<String, Value>> {
        match kind {
            DefaultKind::Reflow => {
                let active = self.active.as_ref()?;
                let (prefs, _) = self.default_reflow_preferences();
                let settings = prefs
                    .apply_to(self.device_reading_settings_for(active.reading.config.viewport));
                let normal = BookPreferences {
                    scroll: prefs.scroll,
                    facing_pages: prefs.facing_pages,
                    ..self.text_preferences_for(settings).ok()?
                };
                to_map(&normal)
            }
            DefaultKind::Fixed => {
                let fixed = self.fixed.as_ref()?;
                let template = self
                    .document_defaults
                    .fixed_for(fixed.entry.library_path())
                    .unwrap_or_else(|| FixedDefaults::for_format(fixed.entry.format));
                to_map(&FixedDefaults::from_view(
                    template.apply(fixed.reading.preferences()),
                ))
            }
        }
    }

    /// Mark each row's default value and give every plain value its template patch.
    pub(super) fn mark_option_defaults(&self, rows: &mut [ConfigRow]) {
        let mut defaults: [Option<Option<Map<String, Value>>>; 2] = [None, None];
        for row in rows {
            let fields = row
                .choices
                .iter()
                .enumerate()
                .filter_map(|(index, choice)| Some((index, self.choice_fields(choice)?)))
                .collect::<Vec<_>>();
            let Some((_, (kind, first))) = fields.first() else {
                continue;
            };
            let kind = *kind;
            if fields.len() < 2 || fields.iter().any(|(_, (other, _))| *other != kind) {
                continue;
            }
            let mut keys = Vec::<String>::new();
            for (_, (_, map)) in &fields[1..] {
                for key in map.keys().chain(first.keys()) {
                    if map.get(key) != first.get(key) && !keys.contains(key) {
                        keys.push(key.clone());
                    }
                }
            }
            if keys.is_empty() {
                continue;
            }
            let slot = usize::from(kind == DefaultKind::Fixed);
            let default = defaults[slot]
                .get_or_insert_with(|| self.default_fields(kind))
                .as_ref();
            for (index, (_, map)) in fields {
                let choice = &mut row.choices[index];
                choice.default = default
                    .is_some_and(|default| keys.iter().all(|key| map.get(key) == default.get(key)));
                choice.default_patch = Some(DefaultPatch {
                    kind,
                    values: keys
                        .iter()
                        .map(|key| (key.clone(), map.get(key).cloned().unwrap_or(Value::Null)))
                        .collect(),
                });
            }
        }
    }

    /// Write a held value's fields into the global new-book template.
    fn save_option_default(&mut self, patch: &DefaultPatch) -> Result<&'static str> {
        let mut templates = self.document_defaults.templates.clone();
        let merge = |base: Map<String, Value>| {
            let mut base = base;
            for (key, value) in &patch.values {
                base.insert(key.clone(), value.clone());
            }
            Value::Object(base)
        };
        match patch.kind {
            DefaultKind::Reflow => {
                let base = templates
                    .reflow
                    .clone()
                    .unwrap_or_else(BookPreferences::for_new_reflow);
                let prefs: BookPreferences =
                    serde_json::from_value(merge(to_map(&base).ok_or("Defaults unavailable")?))?;
                document_defaults::validate_preferences(&prefs)?;
                templates.reflow = Some(prefs);
            }
            DefaultKind::Fixed => {
                let format = self
                    .fixed
                    .as_ref()
                    .ok_or("Open a document first")?
                    .entry
                    .format;
                let base = templates
                    .fixed
                    .unwrap_or_else(|| FixedDefaults::for_format(format));
                let fixed: FixedDefaults =
                    serde_json::from_value(merge(to_map(&base).ok_or("Defaults unavailable")?))?;
                templates.fixed = Some(fixed);
            }
        }
        self.document_defaults.save(templates)?;
        // A folder template for this book's folder wins over the global one.
        let effective = self.default_fields(patch.kind);
        let applies = effective.is_some_and(|fields| {
            patch
                .values
                .iter()
                .all(|(key, value)| fields.get(key).unwrap_or(&Value::Null) == value)
        });
        Ok(if applies {
            "Default saved for new books"
        } else {
            "Default saved; this folder's own defaults still apply here"
        })
    }

    pub(in crate::app) fn open_option_info(&mut self, mut info: OptionInfo) -> Change {
        let language = self.controls.interface_language;
        if info.english == "Font weight"
            && let Some(active) = &self.active
        {
            let delta = active.reading.config.settings.font_weight_delta;
            let weight = crate::font_render::font_weight(400.0, delta) as u16;
            let class = weight_class_label(language, weight);
            info.current = Some(match info.current.take() {
                Some(current) => format!("{current} · {class}"),
                None => class,
            });
            info.extra =
                reading_font_weights(&active.reading.config.fonts).map(|(font, weights)| {
                    language
                        .option_defaults_text(
                            "The reading font {font} provides these weights: {weights}.",
                        )
                        .replace("{font}", &font)
                        .replace(
                            "{weights}",
                            &weights
                                .iter()
                                .map(|&weight| weight_class_label(language, weight))
                                .collect::<Vec<_>>()
                                .join(", "),
                        )
                });
        }
        self.option_info = Some(info);
        Change::Partial
    }

    pub(in crate::app) fn open_option_default_prompt(&mut self, prompt: DefaultPrompt) -> Change {
        self.option_default_prompt = Some(prompt);
        Change::Partial
    }

    pub(in crate::app) fn draw_option_info(&self, canvas: &mut Canvas) {
        let Some(info) = &self.option_info else {
            return;
        };
        let language = self.controls.interface_language;
        canvas.popup(INFO);
        canvas.text(INFO_TITLE, &info.title, TextStyle::new(50).bold());
        let help = option_help(language, &info.english).unwrap_or_else(|| {
            language.option_defaults_text("This option has no further description.")
        });
        let help = match &info.extra {
            Some(extra) => format!("{help} {extra}"),
            None => help.to_owned(),
        };
        canvas.text(INFO_HELP, &help, BODY.lines(6));
        let current = info.current.as_deref().unwrap_or("—");
        canvas.text(
            INFO_CURRENT,
            &format!(
                "{} {current}",
                language.option_defaults_text("Current value:")
            ),
            BODY.bold(),
        );
        if let Some(default) = &info.default {
            canvas.text(
                INFO_DEFAULT,
                &format!(
                    "{} {default}",
                    language.option_defaults_text("Default value:")
                ),
                BODY,
            );
        }
        canvas.button(
            INFO_DONE,
            language.option_defaults_text("Done"),
            true,
            false,
        );
    }

    pub(in crate::app) fn option_info_input(&mut self, input: Input) -> Option<Change> {
        self.option_info.as_ref()?;
        match input {
            Input::Sleep | Input::Wake => None,
            Input::PageBack => {
                self.option_info = None;
                Some(Change::Partial)
            }
            Input::Tap(x, y) if INFO_DONE.contains(x, y) || !INFO.contains(x, y) => {
                self.option_info = None;
                Some(Change::Partial)
            }
            _ => Some(Change::None),
        }
    }

    fn option_default_body(language: InterfaceLanguage, prompt: &DefaultPrompt) -> String {
        language
            .option_defaults_text("Set default {option} to {value}?")
            .replace("{option}", &prompt.option)
            .replace("{value}", &prompt.value)
    }

    fn option_default_sheet(language: InterfaceLanguage, body: &str) -> Sheet<'_> {
        Sheet::centered(
            Rect::new(0, 0, WIDTH as i32, HEIGHT as i32),
            language.option_defaults_text("Set default"),
            body,
            language.option_defaults_text("Set as default"),
        )
    }

    pub(in crate::app) fn draw_option_default_prompt(&self, canvas: &mut Canvas) {
        let Some(prompt) = &self.option_default_prompt else {
            return;
        };
        let language = self.controls.interface_language;
        let body = Self::option_default_body(language, prompt);
        let sheet = Self::option_default_sheet(language, &body);
        sheet.draw(canvas, None);
        canvas.button(
            sheet.button(SheetAction::Cancel),
            language.option_defaults_text("Cancel"),
            false,
            false,
        );
    }

    pub(in crate::app) fn option_default_input(&mut self, input: Input) -> Option<Change> {
        let prompt = self.option_default_prompt.as_ref()?;
        let language = self.controls.interface_language;
        let body = Self::option_default_body(language, prompt);
        let confirm = match input {
            Input::Sleep | Input::Wake => return None,
            Input::PageBack => false,
            Input::Tap(x, y) => match Self::option_default_sheet(language, &body).hit(x, y) {
                Some(SheetAction::Cancel) => false,
                Some(SheetAction::Confirm) => true,
                None => return Some(Change::None),
            },
            _ => return Some(Change::None),
        };
        let prompt = self.option_default_prompt.take()?;
        if confirm {
            match self.save_option_default(&prompt.patch) {
                Ok(message) => {
                    self.notice = Some(language.option_defaults_text(message).to_owned())
                }
                Err(error) => return Some(self.report(error)),
            }
        }
        Some(Change::Partial)
    }
}

/// Reader's own short description of each bottom-menu option, English then Vietnamese. The other interface
/// languages show the English text, like their other untranslated controls.
const OPTION_HELP: &[(&str, &str, &str)] = &[
    (
        "Font size",
        "Tap the bar to choose a size. Tap – or + for half steps, hold for four units, or tap the number to enter an exact size. Hold a segment to set the default for new books.",
        "Chạm thanh để chọn cỡ chữ. Chạm – hoặc + để chỉnh nửa đơn vị, nhấn giữ để chỉnh bốn đơn vị. Chạm số để nhập cỡ chính xác. Giữ một vạch để đặt cỡ mặc định cho sách mới.",
    ),
    (
        "Reading mode",
        "Page turns show one screen at a time; Scroll shows the book as one long strip.",
        "Lật trang hiện từng màn hình; Cuộn hiện sách thành một dải dài.",
    ),
    (
        "Pages",
        "One page or two pages side by side. Two pages need a wide screen.",
        "Một trang hoặc hai trang cạnh nhau. Hai trang cần màn hình rộng.",
    ),
    (
        "Side margins",
        "The empty space at the left and right of the text.",
        "Khoảng trống bên trái và bên phải văn bản.",
    ),
    (
        "L/R margins",
        "Set the left and right margins separately.",
        "Đặt riêng lề trái và lề phải.",
    ),
    (
        "Top and bottom",
        "The empty space above and below the text.",
        "Khoảng trống phía trên và phía dưới văn bản.",
    ),
    (
        "Top",
        "The empty space above the text.",
        "Khoảng trống phía trên văn bản.",
    ),
    (
        "Bottom",
        "The empty space below the text.",
        "Khoảng trống phía dưới văn bản.",
    ),
    (
        "Line spacing",
        "The distance between lines, as a percentage of the normal line height.",
        "Khoảng cách giữa các dòng, tính theo phần trăm chiều cao dòng thường.",
    ),
    (
        "Word spacing",
        "How wide the spaces between words are, and how far they may shrink to fit more words on a line.",
        "Độ rộng khoảng cách giữa các từ, và mức có thể thu hẹp để một dòng chứa thêm từ.",
    ),
    (
        "Word expansion",
        "How far spaces between words may grow in justified lines before letters are spread instead.",
        "Mức khoảng cách giữa các từ được giãn trong dòng căn đều trước khi giãn chữ.",
    ),
    (
        "Letter spacing",
        "Extra space between letters.",
        "Khoảng cách thêm giữa các chữ cái.",
    ),
    (
        "CJK width",
        "The width of Chinese, Japanese and Korean characters, as a percentage of their height.",
        "Độ rộng chữ Trung, Nhật, Hàn, tính theo phần trăm chiều cao.",
    ),
    (
        "Alignment",
        "How lines line up: justified, left, center or right. Book styles may override it.",
        "Cách căn dòng: đều hai bên, trái, giữa hoặc phải. Kiểu của sách có thể ghi đè.",
    ),
    (
        "Hyphenation",
        "Break long words at the end of lines, using the language's hyphenation patterns.",
        "Ngắt từ dài ở cuối dòng theo quy tắc gạch nối của ngôn ngữ.",
    ),
    (
        "Font weight",
        "Makes the text heavier or lighter than the font's normal weight.",
        "Làm chữ đậm hơn hoặc nhạt hơn độ đậm thường của phông.",
    ),
    (
        "Font contrast",
        "Darkens or lightens the text's gray edges. Higher values look blacker on e-ink.",
        "Làm đậm hoặc nhạt viền xám của chữ. Giá trị cao trông đen hơn trên màn hình e-ink.",
    ),
    (
        "Font hinting",
        "Fits letter shapes to the screen's pixels. Hinting makes small text crisper; off keeps the designed shapes.",
        "Khớp nét chữ với điểm ảnh màn hình. Bật giúp chữ nhỏ sắc nét hơn; tắt giữ nguyên hình dáng thiết kế.",
    ),
    (
        "Font kerning",
        "Adjusts the space between particular letter pairs, as the font describes.",
        "Chỉnh khoảng cách giữa một số cặp chữ theo mô tả của phông.",
    ),
    (
        "Embedded fonts",
        "Use the fonts that come inside the book. Off uses your reading font everywhere.",
        "Dùng phông đi kèm trong sách. Tắt thì dùng phông đọc của bạn ở mọi nơi.",
    ),
    (
        "Publisher CSS",
        "Use the book's own styles. Off shows the text with Reader's plain styles.",
        "Dùng kiểu trình bày của sách. Tắt thì hiện văn bản bằng kiểu đơn giản của Reader.",
    ),
    (
        "Render mode",
        "How much of the publisher's layout to follow, from the book's full styling to a plain flow.",
        "Mức theo bố cục của nhà xuất bản, từ đầy đủ kiểu của sách đến dòng chữ đơn giản.",
    ),
    (
        "Base stylesheet",
        "The built-in styles every book starts from. Hold a value to use it for new books.",
        "Kiểu dựng sẵn mà mọi sách bắt đầu. Giữ một giá trị để dùng cho sách mới.",
    ),
    (
        "Style tweaks",
        "Small style changes you can turn on for this book or for all books.",
        "Các chỉnh sửa kiểu nhỏ có thể bật cho sách này hoặc mọi sách.",
    ),
    (
        "Image scaling",
        "How pictures are scaled: smooth scaling looks softer, plain scaling is sharper and faster.",
        "Cách co giãn hình: mượt trông mềm hơn, thường thì sắc và nhanh hơn.",
    ),
    (
        "Night images",
        "Whether pictures are inverted too when page colors are inverted.",
        "Có đảo màu hình ảnh khi đảo màu trang hay không.",
    ),
    (
        "Zoom (dpi)",
        "The resolution text and images are laid out for. Higher values make everything larger.",
        "Độ phân giải dùng để dàn trang chữ và hình. Giá trị cao làm mọi thứ lớn hơn.",
    ),
    (
        "Screen orientation",
        "Turn the page to portrait or landscape.",
        "Xoay trang dọc hoặc ngang.",
    ),
    (
        "Landscape",
        "Which side the top of the page faces in landscape.",
        "Hướng đầu trang khi xoay ngang.",
    ),
    (
        "Keep orientation",
        "Keep this orientation when the device is turned.",
        "Giữ hướng này khi xoay thiết bị.",
    ),
    (
        "Page colors",
        "Original shows black text on white; Inverted shows white text on black.",
        "Gốc hiện chữ đen trên nền trắng; Đảo hiện chữ trắng trên nền đen.",
    ),
    (
        "Top status header",
        "A line above the text with the title, time or other details.",
        "Một dòng phía trên văn bản với tiêu đề, giờ hoặc thông tin khác.",
    ),
    (
        "Zoom to",
        "What fills the screen: the whole page, the page's content without its margins, columns, rows, or a zoom you set.",
        "Phần lấp đầy màn hình: cả trang, nội dung không có lề, cột, hàng, hoặc mức thu phóng bạn đặt.",
    ),
    (
        "Fit",
        "Fit the page or its content to the screen's width, height or both.",
        "Vừa trang hoặc nội dung với chiều rộng, chiều cao màn hình hoặc cả hai.",
    ),
    (
        "Zoom factor",
        "How much a manual zoom enlarges the content.",
        "Mức phóng to nội dung khi thu phóng thủ công.",
    ),
    (
        "Rotation",
        "Turn the page within the screen.",
        "Xoay trang trong màn hình.",
    ),
    (
        "Page gap",
        "The space between pages in scroll mode.",
        "Khoảng cách giữa các trang khi cuộn.",
    ),
    (
        "Page layout",
        "One page or two facing pages.",
        "Một trang hoặc hai trang đối diện.",
    ),
    (
        "Page overlap",
        "When a page turn moves part of a page, keep a strip of the previous view and mark it.",
        "Khi lật trang chỉ dời một phần trang, giữ lại một dải của khung trước và đánh dấu nó.",
    ),
    (
        "Overlap marker",
        "How the kept strip is marked.",
        "Cách đánh dấu dải được giữ lại.",
    ),
    (
        "Reading direction",
        "Turn pages left to right, or right to left for manga and right-to-left books.",
        "Lật trang từ trái sang phải, hoặc phải sang trái cho manga và sách đọc từ phải.",
    ),
    (
        "DjVu render mode",
        "Which layers of a DjVu page are drawn: everything, only the text mask, or only the pictures.",
        "Lớp nào của trang DjVu được vẽ: tất cả, chỉ chữ, hoặc chỉ hình.",
    ),
    (
        "Image dithering",
        "Draw shades of gray with fine dot patterns, which suits photos on e-ink.",
        "Vẽ sắc xám bằng các chấm mịn, hợp với ảnh trên màn hình e-ink.",
    ),
    (
        "Contrast",
        "Darkens scanned pages. Higher values make faint text darker.",
        "Làm đậm trang quét. Giá trị cao làm chữ mờ đậm hơn.",
    ),
    (
        "Scan white level",
        "Turns light gray backgrounds white.",
        "Biến nền xám nhạt thành trắng.",
    ),
    (
        "Dewatermark",
        "Removes faint watermarks behind the text.",
        "Xóa hình mờ nhạt phía sau văn bản.",
    ),
    (
        "Clean background",
        "Removes the paper tint and specks of scanned pages.",
        "Xóa màu giấy và đốm bẩn trên trang quét.",
    ),
    (
        "Auto straighten",
        "Straightens tilted scans, up to the limit set here.",
        "Làm thẳng trang quét bị nghiêng, tối đa theo giới hạn đặt ở đây.",
    ),
    (
        "Text selection",
        "Read the page's text with OCR when the document has no text of its own.",
        "Đọc chữ của trang bằng OCR khi tài liệu không có chữ.",
    ),
];

fn option_help(language: InterfaceLanguage, english: &str) -> Option<&'static str> {
    let english = english
        .strip_suffix(" (hold for default)")
        .unwrap_or(english);
    let english = english.strip_suffix(" (page turns)").unwrap_or(english);
    OPTION_HELP
        .iter()
        .find(|(name, _, _)| *name == english)
        .map(|(_, help, vietnamese)| {
            if language.is_vietnamese() {
                *vietnamese
            } else {
                *help
            }
        })
}

#[cfg(test)]
#[path = "option_defaults/tests.rs"]
mod tests;
