//! Apply link tap and location swipe policies on the reading surface.
//! Explicit link rows and footnote previews use their own direct actions.
use super::*;
use crate::fixed::PdfLink;
use crate::selection::HighlightRect;
use std::collections::BTreeMap;

// KOReader's scaleByDPI(30) rounds up at 300 DPI using its 160 DPI base.
const LINK_TAP_RADIUS: f32 = 57.0;

#[derive(Clone, Copy)]
pub(super) enum LinkPreference {
    Follow,
    LargerArea,
    IgnoreExternal,
    SwipeBack,
    SwipeFollow,
    SwipeIgnoreExternal,
    SwipeLatestBookmark,
    FootnoteBookFont,
    FootnoteJustify,
}

impl LinkPreference {
    pub(super) fn checked(self, controls: ReadingControls) -> bool {
        match self {
            Self::Follow => controls.tap_links.unwrap_or(true),
            Self::LargerArea => controls.larger_tap_area_for_links,
            Self::IgnoreExternal => controls.ignore_external_link_taps,
            Self::SwipeBack => controls.swipe_to_go_back,
            Self::SwipeFollow => controls.swipe_to_follow_nearest_link,
            Self::SwipeIgnoreExternal => controls.swipe_ignore_external_links.unwrap_or(true),
            Self::SwipeLatestBookmark => controls.swipe_to_latest_bookmark,
            Self::FootnoteBookFont => controls.footnote_book_font,
            Self::FootnoteJustify => controls.footnote_justify.unwrap_or(true),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Follow => "Tap to follow links",
            Self::LargerArea => "Allow larger tap area around links",
            Self::IgnoreExternal => "Ignore external links on tap",
            Self::SwipeBack => "Swipe to go back",
            Self::SwipeFollow => "Swipe to follow nearest link",
            Self::SwipeIgnoreExternal => "Ignore external links on swipe",
            Self::SwipeLatestBookmark => "Swipe to jump to latest bookmark",
            Self::FootnoteBookFont => "Use book font in popups",
            Self::FootnoteJustify => "Justify text in popups",
        }
    }

    fn unavailable_reason(self, controls: ReadingControls) -> Option<&'static str> {
        match self {
            Self::LargerArea | Self::IgnoreExternal if !Self::Follow.checked(controls) => {
                Some("Available when tap to follow links is on")
            }
            Self::SwipeIgnoreExternal if !Self::SwipeFollow.checked(controls) => {
                Some("Available when swipe to follow nearest link is on")
            }
            Self::FootnoteBookFont | Self::FootnoteJustify if !controls.footnote_popups => {
                Some("Available when footnote previews are on")
            }
            Self::FootnoteBookFont | Self::FootnoteJustify
                if !Self::Follow.checked(controls) && !Self::SwipeFollow.checked(controls) =>
            {
                Some("Available when tap or swipe to follow links is on")
            }
            _ => None,
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum ReflowLink {
    Internal(Destination),
    Address(String),
    /// A readable file on the device, offered for reading (KOReader's `openFileFromLink`).
    LocalDocument(LocalTarget),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WikipediaTarget {
    pub(super) language: String,
    pub(super) title: String,
}

impl ReflowLink {
    /// `folder` is the folder of the open book; relative links to other files resolve there.
    pub(super) fn resolve(chapter: &str, href: &str, folder: &Path) -> Option<Self> {
        // Keep normal in-book XHTML references internal even if a sibling file
        // with the same name exists in the device folder. A local HTML document
        // can still be opened by an absolute path or a file: URL.
        if is_relative_markup_reference(href)
            && let Ok(target) = Book::resolve_link(chapter, href)
        {
            return Some(Self::Internal(target));
        }
        if let Some(path) = local_document(href, folder) {
            return Some(Self::LocalDocument(path));
        }
        if let Ok(target) = Book::resolve_link(chapter, href) {
            return Some(Self::Internal(target));
        }
        let address = url::Url::parse(href).ok()?;
        (matches!(address.scheme(), "http" | "https")
            && address.has_host()
            && !href.chars().any(char::is_control)
            && href.len() <= 4096)
            .then(|| Self::Address(href.to_owned()))
    }
}

fn is_relative_markup_reference(href: &str) -> bool {
    if href.starts_with('/') || url::Url::parse(href).is_ok() {
        return false;
    }
    let path = href.split(['#', '?']).next().unwrap_or_default();
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "html" | "htm" | "xhtml"
            )
        })
}

/// The black bar KOReader draws in the left margin where a followed link landed. It appears half
/// a second after the jump and is removed a second later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LinkMarker {
    pub(super) y: i32,
    pub(super) height: i32,
    pub(super) width: i32,
    pub(super) shown: bool,
    pub(super) show_at: std::time::Instant,
    pub(super) hide_at: std::time::Instant,
}

const LINK_MARKER_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
const LINK_MARKER_TIME: std::time::Duration = std::time::Duration::from_secs(1);

/// The folder of the open book, where relative links to other files resolve.
fn book_folder(reading: &Reading) -> &Path {
    reading.config.book.parent().unwrap_or(Path::new("/"))
}

/// A document file on the device, and a position requested by its `?pos=` query. Numeric
/// positions are physical-page requests; normalized CREngine XPointers are reflow positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LocalTarget {
    pub(super) path: PathBuf,
    pub(super) page: Option<usize>,
    pub(super) xpointer: Option<String>,
}

/// A link to an existing Reader-openable local item: a `file:` URL, an absolute path, or a path
/// relative to the book's folder. The fragment is ignored. Only formats recognized by Reader
/// qualify, so an ordinary chapter link such as `chapter.xhtml` stays internal even if a file of
/// that name exists.
fn local_document(href: &str, folder: &Path) -> Option<LocalTarget> {
    if href.chars().any(char::is_control) || href.len() > 4096 {
        return None;
    }
    let target = match url::Url::parse(href) {
        Ok(url) if url.scheme() == "file" => url.to_file_path().ok()?,
        Ok(_) => return None,
        Err(_) => {
            let path = percent_decode(href.split(['#', '?']).next()?)?;
            if path.starts_with('/') {
                PathBuf::from(path)
            } else {
                folder.join(path)
            }
        }
    };
    let path = std::fs::canonicalize(target).ok()?;
    is_readable_local_document(&path).then_some(LocalTarget {
        path,
        page: pos_page(href),
        xpointer: pos_xpointer(href),
    })
}

/// The value of KOReader's first-and-only `pos=` query, decoded once as a URL query value.
fn pos_value(href: &str) -> Option<String> {
    let query = href.split_once('?')?.1.split('#').next()?;
    let value = query.strip_prefix("pos=")?;
    if value.len() > 8192 || value.contains('&') {
        return None;
    }
    percent_decode(value)
}

/// The physical page in a `pos=` query, when it is a number from 1 up.
fn pos_page(href: &str) -> Option<usize> {
    pos_value(href)?
        .parse::<usize>()
        .ok()
        .filter(|page| *page >= 1)
}

/// Current KOReader-generated normalized EPUB XPointer. Unsupported position
/// syntaxes are left unapplied instead of being guessed as a chapter or page.
fn pos_xpointer(href: &str) -> Option<String> {
    let value = pos_value(href)?;
    value.starts_with("/body/DocFragment[").then_some(value)
}

fn is_readable_local_document(path: &Path) -> bool {
    path.is_file()
        && crate::library::DocumentFormat::for_path(path)
            .is_some_and(|format| format.has_supported_signature(path))
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Recognize article URLs that KOReader routes to Wikipedia lookup. Require a
/// real language subdomain and the canonical `/wiki/` path; unrelated hosts
/// that merely contain `wikipedia.org` stay ordinary external links.
pub(super) fn wikipedia_target(address: &str) -> Option<WikipediaTarget> {
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let language = host.strip_suffix(".wikipedia.org")?;
    if language == "www" || language.contains('.') || !crate::online_lookup::language(language) {
        return None;
    }
    let slug = url.path().strip_prefix("/wiki/")?.split('/').next()?;
    if slug.is_empty() {
        return None;
    }
    let title = percent_decode(slug)?.replace('_', " ");
    (title.chars().count() <= 150 && !title.chars().any(char::is_control)).then_some(
        WikipediaTarget {
            language: language.to_owned(),
            title,
        },
    )
}

impl Reader {
    /// The marker for a followed internal link, at the vertical position of its target on the
    /// page now open. Notes and links to other documents do not get one.
    pub(super) fn followed_link_marker(
        &self,
        target: &Destination,
        now: std::time::Instant,
    ) -> Option<LinkMarker> {
        let reading = &self.active.as_ref()?.reading;
        let fragment = target.fragment.as_deref()?;
        let anchor = reading.probe.fragment(fragment)?;
        let top = reading.probe.anchor_top(&anchor)?;
        let page_top = reading.probe.page_range(reading.page).start;
        let y = (top - page_top).round() as i32;
        let frame = reading.frame_height() as i32;
        if !(0..frame).contains(&y) {
            return None;
        }
        let settings = reading.config.settings;
        let margin = settings
            .margin_left
            .or(settings.margin_sides)
            .unwrap_or(settings.margin) as i32;
        let width = (margin - 5).max(margin * 4 / 5);
        let height = (settings.font_size * 1.1).round() as i32;
        Some(LinkMarker {
            y,
            height,
            width,
            shown: false,
            show_at: now + LINK_MARKER_DELAY,
            hide_at: now + LINK_MARKER_DELAY + LINK_MARKER_TIME,
        })
    }

    /// Show or remove the followed-link marker when its time comes.
    pub(super) fn poll_link_marker(&mut self, now: std::time::Instant) -> Option<Change> {
        let marker = self.link_marker.as_mut()?;
        if now >= marker.hide_at {
            self.link_marker = None;
            return Some(Change::Partial);
        }
        if !marker.shown && now >= marker.show_at {
            marker.shown = true;
            return Some(Change::Partial);
        }
        None
    }

    /// The black bar, while it is shown, as a page-raster highlight. Overlays drawn straight onto
    /// the canvas are covered by the page picture, so the bar goes into the page itself.
    pub(super) fn link_marker_highlight(&self) -> Option<HighlightRect> {
        self.link_marker
            .filter(|marker| marker.shown)
            .map(|marker| HighlightRect {
                x: 0,
                y: marker.y,
                width: marker.width,
                height: marker.height,
            })
    }

    pub(super) fn link_settings_items(&self) -> Vec<Item> {
        let language = self.controls.interface_language;
        let mut items: Vec<_> = [
            LinkPreference::Follow,
            LinkPreference::LargerArea,
            LinkPreference::IgnoreExternal,
            LinkPreference::SwipeBack,
            LinkPreference::SwipeFollow,
            LinkPreference::SwipeIgnoreExternal,
            LinkPreference::SwipeLatestBookmark,
            LinkPreference::FootnoteBookFont,
        ]
        .into_iter()
        .filter(|setting| {
            !matches!(
                setting,
                LinkPreference::LargerArea | LinkPreference::FootnoteBookFont
            ) || self.active.is_some()
        })
        .map(|setting| {
            if let Some(reason) = setting.unavailable_reason(self.controls) {
                return Item::new(
                    language.link_settings_text(setting.label()),
                    Action::Heading,
                )
                .detail(language.link_settings_text(reason));
            }
            let item = Item::new(
                language.link_settings_text(setting.label()),
                Action::ToggleLinkPreference(setting),
            );
            match setting {
                LinkPreference::SwipeBack => item.detail(
                    language.link_settings_text("Swipe right to return to your previous location"),
                ),
                LinkPreference::SwipeFollow => item.detail(
                    language.link_settings_text("Swipe left from near a link to follow it"),
                ),
                LinkPreference::SwipeLatestBookmark => item.detail(
                    language.link_settings_text("Swipe left when there is no link to follow"),
                ),
                _ => item,
            }
        })
        .collect();
        if self.active.is_some() {
            let size = self.controls.footnote_font_size;
            let item = if let Some(reason) =
                LinkPreference::FootnoteBookFont.unavailable_reason(self.controls)
            {
                Item::new(
                    language.link_settings_text("Footnote popup font size"),
                    Action::Heading,
                )
                .detail(language.link_settings_text(reason))
            } else {
                Item::new(
                    language.link_settings_text("Footnote popup font size"),
                    Action::Show(Screen::FootnoteFontSize(footnote_font::Mode::current(size))),
                )
                .detail(size.description())
            };
            items.push(item);
            let justify = LinkPreference::FootnoteJustify;
            items.push(match justify.unavailable_reason(self.controls) {
                Some(reason) => Item::new(
                    language.link_settings_text(justify.label()),
                    Action::Heading,
                )
                .detail(language.link_settings_text(reason)),
                None => Item::new(
                    language.link_settings_text(justify.label()),
                    Action::ToggleLinkPreference(justify),
                ),
            });
        }
        items
    }

    pub(super) fn toggle_link_preference(&mut self, setting: LinkPreference) -> Result<()> {
        if setting.unavailable_reason(self.controls).is_some() {
            return Ok(());
        }
        let checked = setting.checked(self.controls);
        let mut controls = self.controls;
        match setting {
            LinkPreference::Follow => controls.tap_links = Some(!checked),
            LinkPreference::LargerArea => controls.larger_tap_area_for_links = !checked,
            LinkPreference::IgnoreExternal => controls.ignore_external_link_taps = !checked,
            LinkPreference::SwipeBack => controls.swipe_to_go_back = !checked,
            LinkPreference::SwipeFollow => controls.swipe_to_follow_nearest_link = !checked,
            LinkPreference::SwipeIgnoreExternal => {
                controls.swipe_ignore_external_links = Some(!checked)
            }
            LinkPreference::SwipeLatestBookmark => controls.swipe_to_latest_bookmark = !checked,
            LinkPreference::FootnoteBookFont => controls.footnote_book_font = !checked,
            LinkPreference::FootnoteJustify => controls.footnote_justify = checked.then_some(false),
        }
        self.activate(Action::SetReadingControls(controls))
    }

    fn leftward_link_swipe(&self, input: Input, start_x: f32) -> Option<f32> {
        let Input::Swipe { dx, dy, start_y } = input else {
            return None;
        };
        if self.touch_locked
            || self.selection.is_some()
            || self.pdf_selection.is_some()
            || self.selection_mode
            || self.touch_hold.is_some()
            || !dx.is_finite()
            || !dy.is_finite()
            || -dx <= dy.abs() * 1.5
            || !(0.0..WIDTH as f32).contains(&start_x)
            || !(0.0..HEIGHT as f32).contains(&start_y)
        {
            return None;
        }
        Some(start_y)
    }

    pub(super) fn swipe_nearest_link(&mut self, input: Input, start_x: f32) -> Option<Change> {
        if !self.controls.swipe_to_follow_nearest_link {
            return None;
        }
        let start_y = self.leftward_link_swipe(input, start_x)?;
        self.follow_nearest_link_at(start_x, start_y)
    }

    pub(super) fn follow_nearest_link_at(&mut self, start_x: f32, start_y: f32) -> Option<Change> {
        let internal_only = LinkPreference::SwipeIgnoreExternal.checked(self.controls);
        self.follow_nearest_link_at_with_filter(start_x, start_y, internal_only)
    }

    pub(super) fn follow_nearest_internal_link_at(
        &mut self,
        start_x: f32,
        start_y: f32,
    ) -> Option<Change> {
        self.follow_nearest_link_at_with_filter(start_x, start_y, true)
    }

    fn follow_nearest_link_at_with_filter(
        &mut self,
        start_x: f32,
        start_y: f32,
        internal_only: bool,
    ) -> Option<Change> {
        match self.screen {
            Screen::Book => {
                let reading = &self.active.as_ref()?.reading;
                let (link, x, y) =
                    nearest_reflow_link(reading, start_x, start_y, f32::INFINITY, internal_only)?;
                self.auto_turn.activity(Instant::now());
                Some(self.open_reflow_link(link, x, y))
            }
            Screen::Fixed => {
                let reading = &self.fixed.as_ref()?.reading;
                let link = reading.nearest_link(start_x, start_y, internal_only)?;
                self.auto_turn.activity(Instant::now());
                Some(match self.open_fixed_link(link) {
                    Ok(()) => self.applied_change(),
                    Err(error) => self.report(error),
                })
            }
            _ => None,
        }
    }

    pub(super) fn swipe_latest_bookmark(&mut self, input: Input, start_x: f32) -> Option<Change> {
        if !self.controls.swipe_to_latest_bookmark
            || !matches!(self.screen, Screen::Book | Screen::Fixed)
        {
            return None;
        }
        self.leftward_link_swipe(input, start_x)?;
        self.jump_to_latest_bookmark()
    }

    /// Select the newest saved mark without altering its source data.
    pub(super) fn latest_bookmark_action(&self) -> Option<Action> {
        let state = self.library.state(self.open_book_id()?)?;
        // This selector is also used while the reading menu is open.
        let fixed = self.fixed.is_some();
        let (_, action) = state
            .bookmarks
            .iter()
            .enumerate()
            .map(|(index, mark)| (mark.created_at, Action::Bookmark(index)))
            .chain(
                state
                    .highlights
                    .iter()
                    .enumerate()
                    .filter(|_| !fixed)
                    .map(|(index, mark)| (mark.created_at, Action::Highlight(index))),
            )
            .chain(
                state
                    .pdf_highlights
                    .iter()
                    .filter(|_| fixed)
                    .map(|mark| (mark.created_at, Action::FixedPage(mark.page))),
            )
            .max_by_key(|(created, _)| *created)?;
        Some(action)
    }

    pub(super) fn jump_to_latest_bookmark(&mut self) -> Option<Change> {
        self.latest_bookmark_action()?;
        self.auto_turn.activity(Instant::now());
        Some(match self.start_latest_mark_search() {
            Ok(()) => Change::Partial,
            Err(error) => self.report(error),
        })
    }

    pub(super) fn open_reflow_link(&mut self, link: ReflowLink, x: f32, y: f32) -> Change {
        self.selected_page_link = None;
        match link {
            ReflowLink::Address(address) => self.show_link_address(address),
            ReflowLink::LocalDocument(target) => self.show_local_document(target),
            ReflowLink::Internal(target) => {
                if self.open_note_at(target.clone(), x, y) {
                    return Change::Partial;
                }
                let landed = target.clone();
                match self.follow(target) {
                    Ok(()) => {
                        self.link_marker = self.followed_link_marker(&landed, Instant::now());
                        Change::Partial
                    }
                    Err(error) => self.report(error),
                }
            }
        }
    }

    pub(super) fn selected_link_href(&self) -> Option<String> {
        let selection = self.selection.as_ref()?;
        let reading = &self.active.as_ref()?.reading;
        let (chapter, href) = reading.link_context_in_selection(selection)?;
        ReflowLink::resolve(&chapter, &href, book_folder(reading))?;
        Some(href)
    }

    pub(super) fn follow_selected_link(&mut self) -> Result<()> {
        let link = self.selected_reflow_link()?;
        self.open_selected_reflow_link(link)
    }

    pub(super) fn selected_reflow_link(&self) -> Result<ReflowLink> {
        let selection = self.selection.as_ref().ok_or("Select linked text first")?;
        let reading = &self.active.as_ref().ok_or("No open book")?.reading;
        let (chapter, href) = reading
            .link_context_in_selection(selection)
            .ok_or("Select linked text first")?;
        let folder = book_folder(reading).to_path_buf();
        Ok(ReflowLink::resolve(&chapter, &href, &folder)
            .ok_or("This selected link cannot be opened")?)
    }

    pub(super) fn open_selected_reflow_link(&mut self, link: ReflowLink) -> Result<()> {
        match link {
            ReflowLink::Internal(target) => self.follow(target),
            ReflowLink::Address(address) => {
                self.show_link_address(address);
                Ok(())
            }
            ReflowLink::LocalDocument(target) => {
                self.show_local_document(target);
                Ok(())
            }
        }
    }

    /// Select the next or previous text link on the current reflow page. Like
    /// KOReader, the first step chooses the first/last link and stepping past
    /// either end clears the selection instead of wrapping.
    pub(super) fn select_page_link(&mut self, forward: bool) -> Change {
        if !matches!(self.screen, Screen::Book | Screen::Links) || self.active.is_none() {
            return Change::None;
        }
        let return_to_reading = self.screen == Screen::Links;
        let ignore_external = LinkPreference::SwipeIgnoreExternal.checked(self.controls);
        let links = self.active.as_ref().map_or_else(Vec::new, |active| {
            let reading = &active.reading;
            let folder = book_folder(reading);
            reading
                .page_link_selections()
                .into_iter()
                .filter(|selection| {
                    let Some((chapter, href)) = reading.link_context_in_selection(selection) else {
                        return false;
                    };
                    ReflowLink::resolve(&chapter, &href, folder).is_some_and(|link| {
                        !ignore_external || !matches!(link, ReflowLink::Address(_))
                    })
                })
                .collect()
        });
        if links.is_empty() {
            self.selected_page_link = None;
            self.notice = Some("No eligible text links are visible on this page".into());
            return Change::Partial;
        }
        let current = self
            .selected_page_link
            .as_ref()
            .and_then(|selected| links.iter().position(|link| link == selected));
        let next = match current {
            Some(index) if forward => index.checked_add(1).filter(|index| *index < links.len()),
            Some(index) => index.checked_sub(1),
            None if forward => Some(0),
            None => Some(links.len() - 1),
        };
        let Some(index) = next else {
            self.selected_page_link = None;
            self.notice = Some("No text link selected".into());
            return Change::Partial;
        };
        let selection = links[index].clone();
        let label = selection
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let label = label.chars().take(64).collect::<String>();
        self.auto_turn.activity(Instant::now());
        self.selected_page_link = Some(selection);
        self.notice = Some(format!("Link {} of {} · {label}", index + 1, links.len()));
        if return_to_reading {
            self.show(Screen::Book);
        }
        Change::Partial
    }

    /// Follow the currently selected reflow text link, preserving the normal
    /// note, local-document, external-address and return-history flows.
    pub(super) fn follow_selected_page_link(&mut self) -> Change {
        let Some(selection) = self.selected_page_link.clone() else {
            return self.report("Select a text link first");
        };
        let prepared = (|| {
            let reading = &self.active.as_ref()?.reading;
            let (chapter, href) = reading.link_context_in_selection(&selection)?;
            let link = ReflowLink::resolve(&chapter, &href, book_folder(reading))?;
            let (x, y) = reading
                .highlight_rects(&selection)
                .first()
                .map_or((0.0, 0.0), |rect| {
                    (
                        rect.x as f32 + rect.width as f32 / 2.0,
                        rect.y as f32 + rect.height as f32 / 2.0,
                    )
                });
            Some((link, x, y))
        })();
        let Some((link, x, y)) = prepared else {
            self.selected_page_link = None;
            return self.report("The selected text link is no longer available");
        };
        self.selected_page_link = None;
        self.notice = None;
        self.auto_turn.activity(Instant::now());
        self.open_reflow_link(link, x, y)
    }

    pub(super) fn swipe_back_input(&mut self, input: Input) -> Option<Change> {
        let Input::Swipe { dx, dy, .. } = input else {
            return None;
        };
        if !self.controls.swipe_to_go_back
            || !matches!(self.screen, Screen::Book | Screen::Fixed)
            || self.selection.is_some()
            || self.pdf_selection.is_some()
            || self.selection_mode
            || !dx.is_finite()
            || !dy.is_finite()
            || dx <= dy.abs() * 1.5
        {
            return None;
        }
        if let Some(index) = self.back.len().checked_sub(1) {
            return Some(match self.return_to_location(index) {
                Ok(()) => {
                    self.swipe_back_notice_pending = self.back.is_empty();
                    self.applied_change()
                }
                Err(error) => self.report(error),
            });
        }
        // Let the reader see that the next swipe will turn the page.
        std::mem::take(&mut self.swipe_back_notice_pending)
            .then(|| self.report("Location history is empty."))
    }

    /// Whether a reading tap lands on a link that Reader will follow. KOReader gives these
    /// taps priority over corner and zone actions (readerlink.lua: "Tap on links have
    /// priority over everything"), unless following links is turned off.
    pub(super) fn tap_follows_link(&self, input: Input) -> bool {
        let Input::Tap(x, y) = input else {
            return false;
        };
        match self.screen {
            Screen::Book => self.reflow_tap_link(x, y).is_some(),
            Screen::Fixed => self.fixed_tap_link(x, y).is_some(),
            _ => false,
        }
    }

    pub(super) fn reflow_tap_link(&self, x: f32, y: f32) -> Option<(ReflowLink, f32, f32)> {
        if !LinkPreference::Follow.checked(self.controls) {
            return None;
        }
        let reading = &self.active.as_ref()?.reading;
        let folder = book_folder(reading);
        let (width, _) = self.reading_viewport().dimensions();
        if !(0.0..width as f32).contains(&x) || !(0.0..reading.frame_height() as f32).contains(&y) {
            return None;
        }
        let internal_only = self.controls.ignore_external_link_taps;
        if !internal_only
            && let Some(link) = reading
                .link_context_at(x, y)
                .and_then(|(chapter, href)| ReflowLink::resolve(chapter, href, folder))
        {
            return Some((link, x, y));
        }
        let radius = if self.controls.larger_tap_area_for_links {
            LINK_TAP_RADIUS
        } else if internal_only {
            0.0
        } else {
            return None;
        };
        nearest_reflow_link(reading, x, y, radius, internal_only)
    }

    pub(super) fn fixed_tap_link(&self, x: f32, y: f32) -> Option<PdfLink> {
        if !LinkPreference::Follow.checked(self.controls) {
            return None;
        }
        self.fixed.as_ref()?.reading.link_at(x, y).filter(|link| {
            !self.controls.ignore_external_link_taps || link.target != PdfLinkTarget::External
        })
    }

    pub(super) fn open_fixed_link(&mut self, link: PdfLink) -> Result<()> {
        match link.target {
            PdfLinkTarget::Page(page) => {
                let from = self.fixed.as_ref().map(|fixed| fixed.reading.page());
                let target = self.fixed.as_ref().and_then(|fixed| {
                    fixed.reading.pdf_destination_jump(
                        page,
                        link.destination_point,
                        link.destination_partial,
                    )
                });
                self.follow_fixed(page, target)?;
                // KOReader's "Link from page N" (an Other notification).
                if let Some(from) = from.filter(|from| *from != page) {
                    self.notify_reading(
                        super::reading_notifications::Source::Other,
                        format!("Link from page {}", from + 1),
                    );
                }
                Ok(())
            }
            PdfLinkTarget::External => {
                let address = link
                    .uri
                    .ok_or("This link refers to a resource outside the PDF")?;
                let book_path = self
                    .fixed
                    .as_ref()
                    .map(|fixed| fixed.entry.path.clone())
                    .ok_or("No fixed-page document is open")?;
                let book_path = with_storage(|| self.library.absolute_path(&book_path))?;
                let folder = book_path.parent().unwrap_or(Path::new("/"));
                let target = local_document(&address, folder);
                self.show(self.surface_screen());
                if let Some(target) = target {
                    self.show_local_document(target);
                } else {
                    self.show_link_address(address);
                }
                Ok(())
            }
            PdfLinkTarget::Unavailable => Err("This PDF link is unavailable".into()),
        }
    }

    pub(super) fn page_link_items(&self) -> Vec<Item> {
        if let Some(fixed) = &self.fixed {
            return fixed
                .reading
                .visible_links()
                .into_iter()
                .filter_map(|link| match link.target {
                    PdfLinkTarget::Page(page) => Some(Item::new(
                        fixed_page_label(&fixed.reading, page),
                        Action::OpenFixedLink(link),
                    )),
                    PdfLinkTarget::External => {
                        let address = link.uri.clone()?;
                        Some(
                            Item::new("External link", Action::OpenFixedLink(link)).detail(address),
                        )
                    }
                    PdfLinkTarget::Unavailable => None,
                })
                .collect();
        }
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let reading = &active.reading;
        let folder = book_folder(reading);
        let mut links = Vec::new();
        for part in reading.visible_parts() {
            let Some(probe) = reading.probe_for_chapter(part.chapter) else {
                continue;
            };
            for (label, href) in probe.link_hrefs_in(part.range) {
                if let Some(target) = ReflowLink::resolve(&probe.chapter, href, folder)
                    && !links
                        .iter()
                        .any(|(existing, link)| existing == &label && link == &target)
                {
                    links.push((label, target));
                }
            }
            for band in probe.foreign_bands(part.page) {
                for (label, href, _) in band.layout.note_links() {
                    if let Some(target) =
                        ReflowLink::resolve(&band.layout.note.chapter, href, folder)
                        && !links
                            .iter()
                            .any(|(existing, link)| existing == &label && link == &target)
                    {
                        links.push((label, target));
                    }
                }
            }
        }
        let mut items: Vec<_> = links
            .into_iter()
            .map(|(label, target)| match target {
                ReflowLink::Internal(target) => Item::new(label, Action::Jump(target)),
                ReflowLink::Address(address) => {
                    Item::new(label, Action::OpenLinkAddress(address.clone())).detail(address)
                }
                ReflowLink::LocalDocument(target) => {
                    let detail = target.path.display().to_string();
                    Item::new(label, Action::OpenLocalDocument(target)).detail(detail)
                }
            })
            .collect();
        if !reading.page_link_selections().is_empty() {
            let mut selection_actions = vec![
                Item::new("Previous text link", Action::PageLink(false))
                    .detail("Select the prior link on this page"),
                Item::new("Next text link", Action::PageLink(true))
                    .detail("Select the next link on this page"),
            ];
            if self.selected_page_link.is_some() {
                selection_actions.push(Item::new(
                    "Follow selected text link",
                    Action::FollowSelectedPageLink,
                ));
            }
            selection_actions.append(&mut items);
            items = selection_actions;
        }
        items
    }
}

fn nearest_reflow_link(
    reading: &Reading,
    x: f32,
    y: f32,
    radius: f32,
    internal_only: bool,
) -> Option<(ReflowLink, f32, f32)> {
    let probe = &reading.probe;
    let folder = book_folder(reading);
    let mut nearest = None;
    let mut distance = radius * radius;
    let inside_foreign = probe.foreign_band_at(reading.page, x, y).is_some();
    for part in reading
        .visible_parts()
        .into_iter()
        .filter(|_| !inside_foreign)
    {
        let Some(probe) = reading.probe_for_chapter(part.chapter) else {
            continue;
        };
        let local_x = x - part.x as f32;
        let local_y = y - part.y as f32;
        let content_y = local_y - probe.settings.top_margin() as f32 + part.range.start;
        let top = part.range.start.max(content_y - radius);
        let end = part.range.end.min(content_y + radius);
        if top > end {
            continue;
        }
        let mut consider = |rect: HighlightRect, href: &str| {
            let x0 = rect.x as f32;
            let y0 = rect.y as f32;
            let x1 = (rect.x + rect.width) as f32;
            let y1 = (rect.y + rect.height) as f32;
            let dx = local_x - local_x.clamp(x0, x1);
            let dy = local_y - local_y.clamp(y0, y1);
            let candidate = dx * dx + dy * dy;
            if candidate <= distance
                && (candidate < distance || nearest.is_none())
                && let Some(link) = ReflowLink::resolve(&probe.chapter, href, folder)
                && (!internal_only || matches!(link, ReflowLink::Internal(_)))
            {
                distance = candidate;
                nearest = Some((
                    link,
                    part.x as f32 + (x0 + x1) * 0.5,
                    part.y as f32 + (y0 + y1) * 0.5,
                ));
            }
        };
        let first = probe
            .lines
            .partition_point(|line| line.top < top - probe.settings.text_height() as f32);
        let last = probe.lines.partition_point(|line| line.top <= end);
        let mut visible_spans = BTreeMap::new();
        for line in probe.lines[first..last]
            .iter()
            .filter(|line| line.bottom >= top)
        {
            for (key, span) in line.sources() {
                visible_spans.entry(key).or_insert_with(Vec::new).push(span);
            }
        }
        for (key, spans) in visible_spans {
            let Ok(index) = probe
                .source
                .blocks
                .binary_search_by_key(&key, |block| block.key)
            else {
                continue;
            };
            for link in &probe.source.blocks[index].links {
                if !spans
                    .iter()
                    .any(|span| span.start < link.bytes.end && span.end > link.bytes.start)
                {
                    continue;
                }
                let start = probe.anchor(key, link.bytes.start);
                let end = probe.anchor(key, link.bytes.end);
                for rect in probe.anchor_rects_in(part.range.clone(), &start, &end) {
                    consider(rect, &link.href);
                }
            }
        }
        let image_link_regions: Vec<_> = match &probe.renderer {
            crate::Renderer::Parley(layout) => layout
                .image_link_regions(part.range.clone(), probe.settings)
                .collect(),
            crate::Renderer::Vertical(layout) => layout
                .image_link_regions(part.range.clone(), probe.settings)
                .collect(),
            crate::Renderer::Blitz(_) => Vec::new(),
        };
        for (href, cols, rows) in image_link_regions {
            consider(
                HighlightRect {
                    x: cols.start as i32,
                    y: rows.start as i32,
                    width: cols.len() as i32,
                    height: rows.len() as i32,
                },
                href,
            );
        }
    }
    for band in probe.foreign_bands(reading.page) {
        for (_, href, rects) in band.layout.note_links() {
            for rect in rects {
                let x0 = rect.x as f32;
                let y0 = rect.y as f32 + band.y_offset(reading.page) as f32;
                let x1 = (rect.x + rect.width) as f32;
                let y1 = (rect.y + rect.height) as f32 + band.y_offset(reading.page) as f32;
                let dx = x - x.clamp(x0, x1);
                let dy = y - y.clamp(y0, y1);
                let candidate = dx * dx + dy * dy;
                if candidate <= distance
                    && (candidate < distance || nearest.is_none())
                    && let Some(link) = ReflowLink::resolve(&band.layout.note.chapter, href, folder)
                    && (!internal_only || matches!(link, ReflowLink::Internal(_)))
                {
                    distance = candidate;
                    nearest = Some((link, (x0 + x1) * 0.5, (y0 + y1) * 0.5));
                }
            }
        }
    }
    nearest
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod local_document_tests {
    use super::*;
    use crate::app::tests::Fixture;
    use std::io::Write as _;

    fn is_local(link: Option<ReflowLink>, expected: &Path) -> bool {
        matches!(link, Some(ReflowLink::LocalDocument(target)) if target.path == expected)
    }

    #[test]
    fn local_documents_resolve_only_existing_book_files_and_keep_chapter_links_internal() {
        let fixture = Fixture::new();
        let folder = fixture.root.clone();
        let other = folder.join("Harbor notes.epub");
        std::fs::write(&other, b"not read by the resolver").unwrap();
        std::fs::write(folder.join("chapter.xhtml"), b"<html/>").unwrap();
        let expected = std::fs::canonicalize(&other).unwrap();
        let chapter = "EPUB/text/one.xhtml";

        assert!(is_local(
            ReflowLink::resolve(chapter, "Harbor%20notes.epub", &folder),
            &expected
        ));
        assert!(is_local(
            ReflowLink::resolve(chapter, "Harbor%20notes.epub?pos=12#part", &folder),
            &expected
        ));
        // The page of a numeric pos query is kept; a non-numeric position is not applied.
        assert!(matches!(
            ReflowLink::resolve(chapter, "Harbor%20notes.epub?pos=3", &folder),
            Some(ReflowLink::LocalDocument(LocalTarget { page: Some(3), .. }))
        ));
        assert!(matches!(
            ReflowLink::resolve(chapter, "Harbor%20notes.epub?pos=3#part", &folder),
            Some(ReflowLink::LocalDocument(LocalTarget { page: Some(3), .. }))
        ));
        let xpointer = "/body/DocFragment[2]/body/p[1]/text().4";
        let encoded = "Harbor%20notes.epub?pos=%2Fbody%2FDocFragment%5B2%5D%2Fbody%2Fp%5B1%5D%2Ftext%28%29.4#ignored";
        assert!(matches!(
            ReflowLink::resolve(chapter, encoded, &folder),
            Some(ReflowLink::LocalDocument(LocalTarget {
                page: None,
                xpointer: Some(value),
                ..
            })) if value == xpointer
        ));
        // KOReader applies `?pos=` only when it is the first and only query value.
        for href in [
            "Harbor%20notes.epub?mode=read&pos=3",
            "Harbor%20notes.epub?pos=3&mode=read",
            "Harbor%20notes.epub?pos=%2Fbody%2FDocFragment%5B2%5D%2Fbody%2Fp%5B1%5D%2Ftext%28%29.4&mode=read",
            "Harbor%20notes.epub?pos=0",
        ] {
            assert!(matches!(
                ReflowLink::resolve(chapter, href, &folder),
                Some(ReflowLink::LocalDocument(LocalTarget {
                    page: None,
                    xpointer: None,
                    ..
                }))
            ));
        }
        assert!(matches!(
            ReflowLink::resolve(chapter, "Harbor%20notes.epub?pos=/body/p[2]", &folder),
            Some(ReflowLink::LocalDocument(LocalTarget {
                page: None,
                xpointer: None,
                ..
            }))
        ));
        let url = url::Url::from_file_path(&other).unwrap();
        assert!(is_local(
            ReflowLink::resolve(chapter, url.as_str(), &folder),
            &expected
        ));
        assert!(is_local(
            ReflowLink::resolve(chapter, other.to_str().unwrap(), &folder),
            &expected
        ));
        // A chapter link keeps resolving inside the book even when a file of that name exists.
        assert!(matches!(
            ReflowLink::resolve(chapter, "chapter.xhtml", &folder),
            Some(ReflowLink::Internal(_))
        ));
        // A missing book file is not offered; it stays an ordinary internal link.
        assert!(!matches!(
            ReflowLink::resolve(chapter, "missing.epub", &folder),
            Some(ReflowLink::LocalDocument(_))
        ));
        std::fs::create_dir(folder.join("ordinary directory.epub")).unwrap();
        assert!(!matches!(
            ReflowLink::resolve(chapter, "ordinary%20directory.epub", &folder),
            Some(ReflowLink::LocalDocument(_))
        ));
        let folder_book = folder.join("Folder format.epub");
        std::fs::create_dir(&folder_book).unwrap();
        let marker = folder_book.join("mimetype");
        std::fs::write(&marker, b"application/epub+zip").unwrap();
        let marker = std::fs::canonicalize(marker).unwrap();
        assert!(is_local(
            ReflowLink::resolve(chapter, "Folder%20format.epub/mimetype", &folder),
            &marker
        ));
        assert!(matches!(
            ReflowLink::resolve(chapter, "https://example.org/harbor", &folder),
            Some(ReflowLink::Address(_))
        ));
    }

    #[test]
    fn local_document_links_include_every_reader_supported_format() {
        let fixture = Fixture::new();
        let folder = fixture.root.clone();
        let chapter = "EPUB/text/one.xhtml";
        let supported = [
            "manual.htmlz",
            "manual.docx",
            "manual.doc",
            "manual.odt",
            "cover.png",
            "cover.svg",
        ];
        for name in supported {
            let path = folder.join(name);
            std::fs::write(&path, b"format probe").unwrap();
            assert!(
                matches!(
                    ReflowLink::resolve(chapter, name, &folder),
                    Some(ReflowLink::LocalDocument(_))
                ),
                "{name} should be offered because Reader has an opener for it"
            );
        }

        // HTML can be opened as another local document by an explicit file URL;
        // a relative .html link retains its in-book meaning.
        let html = folder.join("local manual.html");
        std::fs::write(&html, b"format probe").unwrap();
        let html_url = url::Url::from_file_path(html).unwrap();
        assert!(matches!(
            ReflowLink::resolve(chapter, html_url.as_str(), &folder),
            Some(ReflowLink::LocalDocument(_))
        ));

        for name in ["untyped.zip", "untyped.rar"] {
            let path = folder.join(name);
            std::fs::write(&path, b"format probe").unwrap();
            assert!(
                !matches!(
                    ReflowLink::resolve(chapter, name, &folder),
                    Some(ReflowLink::LocalDocument(_))
                ),
                "{name} has no compatible local Reader opener"
            );
        }

        let archive_path = folder.join("Readable archive.zip");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&archive_path).unwrap());
        archive
            .start_file("notes.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"A readable archive entry.").unwrap();
        archive.finish().unwrap();
        let archive_path = std::fs::canonicalize(archive_path).unwrap();
        assert!(is_local(
            ReflowLink::resolve(chapter, "Readable%20archive.zip", &folder),
            &archive_path
        ));
    }
}

#[cfg(test)]
mod wikipedia_link_tests {
    use super::*;

    #[test]
    fn wikipedia_links_require_a_language_host_and_decode_article_titles() {
        assert_eq!(
            wikipedia_target("https://en.wikipedia.org/wiki/Kindle_Paperwhite?oldid=4#Models"),
            Some(WikipediaTarget {
                language: "en".into(),
                title: "Kindle Paperwhite".into(),
            })
        );
        assert_eq!(
            wikipedia_target("http://fr.wikipedia.org/wiki/%C3%89cran_%C3%A0_encre"),
            Some(WikipediaTarget {
                language: "fr".into(),
                title: "Écran à encre".into(),
            })
        );
        for address in [
            "https://wikipedia.org/wiki/Kindle",
            "https://www.wikipedia.org/wiki/Kindle",
            "https://en.wikipedia.org.example/wiki/Kindle",
            "https://en.wikipedia.org@evil.example/wiki/Kindle",
            "https://:secret@en.wikipedia.org/wiki/Kindle",
            "https://en.wikipedia.org/wiki/%00",
            "https://en.wikipedia.org/w/index.php?title=Kindle",
        ] {
            assert_eq!(wikipedia_target(address), None, "{address}");
        }
    }
}
