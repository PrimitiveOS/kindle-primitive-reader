//! Resolve generated quotation marks in publisher DOM order.
#[cfg(test)]
mod tests;

use super::{BookStyle, ContentPart, Element, Generated, Side, Style, expand};
use crate::{Result, Settings, epub::Book, user_styles};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_CACHED_LANGUAGES: usize = 128;
// Normal, unjoined-note, and ordinary-flow retry profiles can coexist.
const MAX_CACHED_PROFILES: usize = 3;
const FOREGROUND_CHECKPOINTS: usize = 12;
const LEGACY_PREFIX_CHAPTERS: usize = 16;
const LEGACY_PREFIX_BYTES: usize = 512 * 1024;
const FOREGROUND_CHAPTERS: usize = 24;
const FOREGROUND_BYTES: usize = 768 * 1024;
const FOREGROUND_TIME: Duration = Duration::from_millis(120);
const WORKER_PREFIX_CHAPTERS: usize = 512;
const WORKER_PREFIX_BYTES: usize = 16 * 1024 * 1024;
const WORKER_PREFIX_TIME: Duration = Duration::from_secs(5);

#[cfg(test)]
thread_local! {
    static HISTORICAL_ITEMS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_historical_items() -> usize {
    HISTORICAL_ITEMS.replace(0)
}

#[derive(Clone, Copy)]
pub(crate) enum Token {
    Open,
    Close,
    SilentOpen,
    SilentClose,
}

impl Token {
    pub(super) fn parse(word: &str) -> Option<Self> {
        if word.eq_ignore_ascii_case("open-quote") {
            Some(Self::Open)
        } else if word.eq_ignore_ascii_case("close-quote") {
            Some(Self::Close)
        } else if word.eq_ignore_ascii_case("no-open-quote") {
            Some(Self::SilentOpen)
        } else if word.eq_ignore_ascii_case("no-close-quote") {
            Some(Self::SilentClose)
        } else {
            None
        }
    }

    pub(super) fn output_bytes(self) -> usize {
        match self {
            Self::Open | Self::Close => 6,
            Self::SilentOpen | Self::SilentClose => 0,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Depths(HashSet<Box<str>>);

pub(crate) struct Checkpoints(
    Vec<(Profile, Vec<Checkpoint>)>,
    bool,
    Option<ExactPrefix>,
    Option<QuoteNeed>,
);

#[derive(Clone, PartialEq)]
struct Profile {
    settings: Settings,
    user: user_styles::Snapshot,
    shaping_language: Option<parley::Language>,
    main: Box<str>,
}

struct Checkpoint {
    chapter: usize,
    depths: Depths,
}

struct Incoming {
    depths: Depths,
    reusable: bool,
}

/// An exact incoming depth for one target chapter and style profile.
/// Depths may be narrowed to the target's languages, so the result must not
/// be treated as a reusable prefix for another chapter unless `reusable`.
pub(crate) struct ExactPrefix {
    profile: Profile,
    chapter: usize,
    depths: Depths,
    reusable: bool,
}

/// The effective profile and chapter whose foreground prefix was incomplete.
#[derive(Clone, PartialEq)]
pub(crate) struct QuoteNeed {
    pub(crate) chapter: usize,
    pub(crate) settings: Settings,
    pub(crate) styles: user_styles::Snapshot,
    pub(crate) shaping_language: Option<parley::Language>,
    pub(crate) main_language: String,
}

impl Checkpoints {
    pub(crate) fn snapshot() -> Self {
        Self(Vec::new(), false, None, None)
    }

    pub(crate) fn foreground() -> Self {
        Self(Vec::new(), true, None, None)
    }

    pub(crate) fn install_exact(&mut self, exact: ExactPrefix) {
        self.2 = Some(exact);
    }

    pub(crate) fn need(&self) -> Option<QuoteNeed> {
        self.3.clone()
    }

    pub(crate) fn set_need(&mut self, need: QuoteNeed) {
        self.3 = Some(need);
    }

    #[cfg(test)]
    pub(crate) fn latest(&self) -> Option<usize> {
        self.0
            .iter()
            .flat_map(|(_, checkpoints)| checkpoints)
            .map(|point| point.chapter)
            .max()
    }

    fn before(&self, profile: &Profile, chapter: usize) -> (usize, Depths) {
        self.0
            .iter()
            .find(|(key, _)| key == profile)
            .and_then(|(_, checkpoints)| {
                checkpoints
                    .iter()
                    .filter(|point| point.chapter <= chapter)
                    .max_by_key(|point| point.chapter)
            })
            .map_or_else(Default::default, |point| {
                (point.chapter, point.depths.clone())
            })
    }

    fn record(&mut self, profile: Profile, start: usize, chapter: usize, depths: &Depths) {
        if start == chapter {
            return;
        }
        let mut checkpoints = self
            .0
            .iter()
            .position(|(key, _)| key == &profile)
            .map(|index| self.0.remove(index).1)
            .unwrap_or_default();
        let point = Checkpoint {
            chapter,
            depths: depths.clone(),
        };
        if self.1 {
            // Keep recent exact boundaries for back and forward turns.
            checkpoints.retain(|point| point.chapter != chapter);
            if checkpoints.len() == FOREGROUND_CHECKPOINTS {
                checkpoints.remove(0);
            }
            checkpoints.push(point);
        } else if let Some(prior) = checkpoints.iter_mut().find(|point| point.chapter == start) {
            *prior = point;
        } else {
            // Preserve the forward checkpoint when indexing checked a later
            // visible chapter first and then restarted from the beginning.
            if checkpoints.len() == 2 {
                let earliest = usize::from(checkpoints[0].chapter > checkpoints[1].chapter);
                checkpoints.swap_remove(earliest);
            }
            checkpoints.push(point);
        }
        if self.0.len() == MAX_CACHED_PROFILES {
            self.0.remove(0);
        }
        self.0.push((profile, checkpoints));
    }
}

pub(crate) fn render(
    book: &mut Book,
    chapter: Option<usize>,
    settings: Settings,
    user: &user_styles::Snapshot,
    shaping_language: Option<parley::Language>,
    main: &str,
    elements: &[Element],
    styles: &mut [Style],
    plan: Plan<'_>,
    check_cancelled: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let has_plan = !plan.is_empty();
    let incoming = if let Some(chapter) = chapter {
        if !has_plan {
            book.quote_prefixes
                .as_ref()
                .filter(|cache| cache.1)
                .and_then(|cache| {
                    let profile = Profile {
                        settings,
                        user: user.clone(),
                        shaping_language,
                        main: main.into(),
                    };
                    let (start, depths) = cache.before(&profile, chapter);
                    (start == chapter).then_some(Incoming {
                        depths,
                        reusable: true,
                    })
                })
        } else {
            prefix(
                book,
                chapter,
                settings,
                user,
                shaping_language,
                main,
                elements,
                check_cancelled,
            )?
        }
    } else {
        None
    };
    if let Some(cache) = book.quote_prefixes.as_mut().filter(|cache| cache.1) {
        cache.3 = match (chapter, has_plan, incoming.is_none()) {
            (Some(chapter), true, true) => Some(QuoteNeed {
                chapter,
                settings,
                styles: user.clone(),
                shaping_language,
                main_language: main.into(),
            }),
            _ => None,
        };
    }
    let reusable = incoming.as_ref().is_some_and(|depth| depth.reusable);
    let mut depths = incoming.map_or_else(Depths::default, |incoming| incoming.depths);
    plan.resolve(
        elements,
        styles,
        main,
        settings.typography.respect_embedded,
        &mut depths,
    );
    if reusable
        && depths.0.len() <= MAX_CACHED_LANGUAGES
        && let Some(chapter) = chapter
        && let Some(cache) = book.quote_prefixes.as_mut().filter(|cache| cache.1)
    {
        let profile = Profile {
            settings,
            user: user.clone(),
            shaping_language,
            main: main.into(),
        };
        cache.record(profile, chapter, chapter + 1, &depths);
    }
    Ok(())
}

fn prefix(
    book: &mut Book,
    chapter: usize,
    settings: Settings,
    user: &user_styles::Snapshot,
    shaping_language: Option<parley::Language>,
    main: &str,
    current: &[Element],
    check_cancelled: &dyn Fn() -> Result<()>,
) -> Result<Option<Incoming>> {
    let since = Instant::now();
    scan_prefix(
        book,
        chapter,
        settings,
        user,
        shaping_language,
        main,
        current,
        check_cancelled,
        &|| since.elapsed() >= FOREGROUND_TIME,
        false,
    )
}

fn scan_prefix(
    book: &mut Book,
    chapter: usize,
    settings: Settings,
    user: &user_styles::Snapshot,
    shaping_language: Option<parley::Language>,
    main: &str,
    current: &[Element],
    check_cancelled: &dyn Fn() -> Result<()>,
    deadline_reached: &dyn Fn() -> bool,
    worker_budget: bool,
) -> Result<Option<Incoming>> {
    if chapter == 0 || !book.is_reflowable_epub() {
        return Ok(Some(Incoming {
            depths: Depths::default(),
            reusable: true,
        }));
    }
    let profile = Profile {
        settings,
        user: user.clone(),
        shaping_language,
        main: main.into(),
    };
    if let Some(exact) = book
        .quote_prefixes
        .as_ref()
        .and_then(|cache| cache.2.as_ref())
        .filter(|exact| exact.chapter == chapter && exact.profile == profile)
    {
        return Ok(Some(Incoming {
            depths: exact.depths.clone(),
            reusable: exact.reusable,
        }));
    }
    let (start, mut depths) = book
        .quote_prefixes
        .as_ref()
        .map_or_else(Default::default, |cache| cache.before(&profile, chapter));
    let foreground = book.quote_prefixes.as_ref().is_none_or(|cache| cache.1);
    let within_legacy_chapters = chapter <= LEGACY_PREFIX_CHAPTERS;
    let mut bytes = 0_usize;
    let mut end = start;
    let mut wanted = None;
    for index in start..chapter {
        check_cancelled()?;
        if worker_budget && deadline_reached() {
            return Err("The EPUB quote prefix exceeded its preparation time limit".into());
        }
        if worker_budget && index - start >= WORKER_PREFIX_CHAPTERS {
            return Err("The EPUB quote prefix exceeds the chapter limit".into());
        }
        // The earlier foreground path supported this finite prefix even on
        // slow hardware. Apply the deadline only outside that window.
        if foreground
            && (index - start == FOREGROUND_CHAPTERS
                || ((!within_legacy_chapters || bytes > LEGACY_PREFIX_BYTES) && deadline_reached()))
        {
            break;
        }
        let Ok(xhtml) = book.chapter(index) else {
            check_cancelled()?;
            return Ok(None);
        };
        bytes = bytes
            .checked_add(xhtml.len())
            .ok_or("The EPUB quote prefix is too large")?;
        if worker_budget && bytes > WORKER_PREFIX_BYTES {
            return Err("The EPUB quote prefix exceeds the decoded text limit".into());
        }
        if foreground
            && (bytes > FOREGROUND_BYTES
                || (within_legacy_chapters && bytes > LEGACY_PREFIX_BYTES && deadline_reached()))
        {
            break;
        }
        #[cfg(test)]
        HISTORICAL_ITEMS.set(HISTORICAL_ITEMS.get() + 1);
        if advance_chapter(book, index, &xhtml, &profile, wanted.as_ref(), &mut depths).is_err() {
            check_cancelled()?;
            return Ok(None);
        }
        end = index + 1;
        if wanted.is_none() && depths.0.len() > MAX_CACHED_LANGUAGES {
            // Depth is independent per language. Limit the working set to the
            // current chapter's language keys if the publication has more.
            let mut keys = HashSet::from([main]);
            if settings.typography.respect_embedded {
                keys.extend(
                    current
                        .iter()
                        .filter_map(|element| element.quote_language.as_deref()),
                );
            }
            depths.0.retain(|language| keys.contains(language.as_ref()));
            wanted = Some(keys);
        }
    }
    check_cancelled()?;
    if wanted.is_none()
        && let Some(cache) = book.quote_prefixes.as_mut()
    {
        cache.record(profile, start, end, &depths);
    }
    Ok((end == chapter).then_some(Incoming {
        depths,
        reusable: wanted.is_none(),
    }))
}

/// Prepare the exact incoming depth from an immutable snapshot. The caller
/// owns and validates the publication stamp before installing this result.
pub(crate) fn prepare_exact(
    book: &mut Book,
    chapter: usize,
    settings: Settings,
    user: &user_styles::Snapshot,
    shaping_language: Option<parley::Language>,
    main: &str,
    check_cancelled: &dyn Fn() -> Result<()>,
) -> Result<ExactPrefix> {
    let started = Instant::now();
    if !book.is_reflowable_epub() || book.quote_prefixes.as_ref().is_none_or(|cache| cache.1) {
        return Err("Exact quote preparation requires an EPUB snapshot".into());
    }
    if chapter > WORKER_PREFIX_CHAPTERS {
        return Err("The EPUB quote prefix exceeds the chapter limit".into());
    }
    check_cancelled()?;
    let href = book
        .chapters
        .get(chapter)
        .ok_or("That EPUB chapter is unavailable")?
        .href
        .clone();
    let xhtml = book.chapter(chapter)?;
    check_cancelled()?;
    let source = book.chapter_source_with_language(
        &href,
        &xhtml,
        shaping_language,
        settings.typography.respect_embedded,
    )?;
    let incoming = scan_prefix(
        book,
        chapter,
        settings,
        user,
        shaping_language,
        main,
        &source.elements,
        check_cancelled,
        &|| started.elapsed() >= WORKER_PREFIX_TIME,
        true,
    )?
    .ok_or("The EPUB quote prefix could not be prepared")?;
    check_cancelled()?;
    Ok(ExactPrefix {
        profile: Profile {
            settings,
            user: user.clone(),
            shaping_language,
            main: main.into(),
        },
        chapter,
        depths: incoming.depths,
        reusable: incoming.reusable,
    })
}

fn advance_chapter(
    book: &mut Book,
    index: usize,
    xhtml: &str,
    profile: &Profile,
    wanted: Option<&HashSet<&str>>,
    depths: &mut Depths,
) -> Result<()> {
    let href = book
        .chapters
        .get(index)
        .ok_or("That EPUB chapter is unavailable")?
        .href
        .clone();
    let settings = profile.settings;
    let source = book.chapter_source_with_language(
        &href,
        xhtml,
        profile.shaping_language,
        settings.typography.respect_embedded,
    )?;
    let author = BookStyle::load_for_flow_with_media(
        book,
        &href,
        &source,
        settings.publisher_styles,
        &profile.user,
        settings.base_stylesheet,
        Some(crate::book_style::MediaContext::from_settings(settings)),
    )?;
    let targets = if book.spine_rtl {
        None
    } else {
        crate::footnotes::in_page::Targets::epub_for_settings(
            &href,
            xhtml,
            &source,
            settings,
            &profile.user,
        )
    };
    let (_, quotes) = author.compute_deferred_quotes(&source.elements, settings, targets.as_ref());
    quotes.visit(
        &source.elements,
        &profile.main,
        settings.typography.respect_embedded,
        |part, language| {
            if wanted.is_none_or(|keys| keys.contains(language)) {
                for part in part.parts {
                    let ContentPart::Quote(_) = part else { break };
                    depths.advance(language);
                }
            }
        },
    );
    Ok(())
}

impl Depths {
    // Each token toggles the pair. Signed counts and unmatched closes have
    // the same alternation, so even-depth languages need no entry.
    fn advance(&mut self, language: &str) -> bool {
        let was_odd = self.0.remove(language);
        if !was_odd {
            self.0.insert(language.into());
        }
        was_odd
    }

    fn append(&mut self, language: &str, token: Token, output: &mut String) {
        let opening = matches!(token, Token::Open | Token::SilentOpen);
        let pair = usize::from(self.advance(language) == opening);
        if matches!(token, Token::SilentOpen | Token::SilentClose) {
            return;
        }
        let (left, right) = pairs(language)[pair];
        if opening {
            output.push(left);
            output.push('\u{2060}');
        } else {
            output.push('\u{2060}');
            output.push(right);
        }
    }
}

fn pairs(language: &str) -> [(char, char); 2] {
    let language = language.as_bytes();
    let starts = |prefix: &[u8]| {
        language
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            && language.get(prefix.len()).is_none_or(|&next| next == b'-')
    };
    // Pinned CRE's quote table is based on the WHATWG language defaults.
    // Keep regional entries before their base language and require a complete
    // subtag boundary when matching.
    const SPECS: &[(&str, [(char, char); 2])] = &[
        ("af", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("agq", [('\u{201e}', '\u{201d}'), ('\u{201a}', '\u{2019}')]),
        ("ak", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("am", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("ar", [('\u{201d}', '\u{201c}'), ('\u{2019}', '\u{2018}')]),
        ("asa", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ast", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("az-cyrl", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("az", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("bas", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("bem", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("bez", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("be", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("bg", [('\u{201e}', '\u{201c}'), ('\u{2018}', '\u{2019}')]),
        ("bm", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("bn", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("brx", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("br", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        (
            "bs-cyrl",
            [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')],
        ),
        ("bs", [('\u{201e}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ca", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("cgg", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("chr", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("cs", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("cy", [('\u{2018}', '\u{2019}'), ('\u{201c}', '\u{201d}')]),
        ("dav", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("da", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("de", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("dje", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("dsb", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("dua", [('\u{ab}', '\u{bb}'), ('\u{2018}', '\u{2019}')]),
        ("dyo", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("dz", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ebu", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ee", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("el", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("en", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("eo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("es", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("et", [('\u{201e}', '\u{201c}'), ('\u{ab}', '\u{bb}')]),
        ("eu", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("ewo", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("fa", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("ff", [('\u{201e}', '\u{201d}'), ('\u{201a}', '\u{2019}')]),
        ("fil", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("fi", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("fo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("fr-ch", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("fr", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("fur", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("ga", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("gd", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("gl", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("gsw", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("guz", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("gu", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ha", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("he", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("hi", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("hr", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("hsb", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("hu", [('\u{201e}', '\u{201d}'), ('\u{bb}', '\u{ab}')]),
        ("hy", [('\u{ab}', '\u{bb}'), ('\u{ab}', '\u{bb}')]),
        ("id", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ig", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("is", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("it", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("ja", [('\u{300c}', '\u{300d}'), ('\u{300e}', '\u{300f}')]),
        ("jgo", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("jmc", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("kab", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("kam", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ka", [('\u{201e}', '\u{201c}'), ('\u{2018}', '\u{2019}')]),
        ("kde", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("kea", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("khq", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ki", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("kkj", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("kk", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("kln", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("km", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("kn", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ko", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ksb", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ksf", [('\u{ab}', '\u{bb}'), ('\u{2018}', '\u{2019}')]),
        ("ky", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("la-lit", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("la", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("lag", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("lb", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("lg", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ln", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("lo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("lrc", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("lt", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("luo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("luy", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("lu", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("lv", [('\u{201c}', '\u{201d}'), ('\u{201e}', '\u{201d}')]),
        ("mas", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mer", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mfe", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mgo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mg", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("mk", [('\u{201e}', '\u{201c}'), ('\u{2019}', '\u{2018}')]),
        ("ml", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mn", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mr", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ms", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mt", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mua", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("my", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("mzn", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("naq", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("nb", [('\u{ab}', '\u{bb}'), ('\u{2018}', '\u{2019}')]),
        ("nd", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ne", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("nl", [('\u{2018}', '\u{2019}'), ('\u{201c}', '\u{201d}')]),
        ("nmg", [('\u{201e}', '\u{201d}'), ('\u{ab}', '\u{bb}')]),
        ("nnh", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("nn", [('\u{ab}', '\u{bb}'), ('\u{2018}', '\u{2019}')]),
        ("nus", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("nyn", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("oc", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("pa", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("pl", [('\u{201e}', '\u{201d}'), ('\u{ab}', '\u{bb}')]),
        ("pms", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        (
            "pt-br",
            [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')],
        ),
        ("pt-pt", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("pt", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("rm", [('\u{ab}', '\u{bb}'), ('\u{2039}', '\u{203a}')]),
        ("rn", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("rof", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ro", [('\u{201e}', '\u{201d}'), ('\u{ab}', '\u{bb}')]),
        ("ru", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("rwk", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("rw", [('\u{ab}', '\u{bb}'), ('\u{2018}', '\u{2019}')]),
        ("sah", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("saq", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("sbp", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("seh", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ses", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("sg", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        ("shi-latn", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201d}')]),
        ("shi", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201d}')]),
        ("si", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("sk", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("sl", [('\u{201e}', '\u{201c}'), ('\u{201a}', '\u{2018}')]),
        ("sn", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("so", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("sq", [('\u{ab}', '\u{bb}'), ('\u{201c}', '\u{201d}')]),
        (
            "sr-latn",
            [('\u{201e}', '\u{201c}'), ('\u{2018}', '\u{2018}')],
        ),
        ("sr", [('\u{201e}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("sv", [('\u{201d}', '\u{201d}'), ('\u{2019}', '\u{2019}')]),
        ("sw", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("ta", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("teo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("te", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("th", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        (
            "ti-er",
            [('\u{2018}', '\u{2019}'), ('\u{201c}', '\u{201d}')],
        ),
        ("tk", [('\u{201c}', '\u{201d}'), ('\u{201c}', '\u{201d}')]),
        ("to", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("tr", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("twq", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("tzm", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("uk", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201c}')]),
        ("ur", [('\u{201d}', '\u{201c}'), ('\u{2019}', '\u{2018}')]),
        (
            "uz-cyrl",
            [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')],
        ),
        ("uz", [('\u{201c}', '\u{201d}'), ('\u{2019}', '\u{2018}')]),
        (
            "vai-latn",
            [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')],
        ),
        ("vai", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("vi", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("vun", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("xog", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("yav", [('\u{ab}', '\u{bb}'), ('\u{ab}', '\u{bb}')]),
        ("yo", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        (
            "yue-hans",
            [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')],
        ),
        ("yue", [('\u{300c}', '\u{300d}'), ('\u{300e}', '\u{300f}')]),
        ("zgh", [('\u{ab}', '\u{bb}'), ('\u{201e}', '\u{201d}')]),
        (
            "zh-hant",
            [('\u{300c}', '\u{300d}'), ('\u{300e}', '\u{300f}')],
        ),
        ("zh", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
        ("zu", [('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')]),
    ];
    for (tag, pair) in SPECS {
        if starts(tag.as_bytes()) {
            return *pair;
        }
    }
    [('“', '”'), ('‘', '’')]
}

pub(super) struct Pending<'a> {
    pub(super) host: usize,
    pub(super) side: Side,
    pub(super) parts: &'a [ContentPart],
    pub(super) style: Option<Style>,
    pub(super) block: bool,
    pub(super) inline_block: bool,
    pub(super) margins: [Option<crate::book_style::CssLength>; 2],
}

#[derive(Default)]
pub(crate) struct Plan<'a>(pub(super) Vec<Pending<'a>>);

impl Plan<'_> {
    pub(in crate::book_style) fn scale_dpi(&mut self, dpi: u16) {
        if dpi == 96 {
            return;
        }
        for part in &mut self.0 {
            if let Some(style) = &mut part.style {
                super::scale_generated_style_for_dpi(style, dpi);
            }
            part.margins = part
                .margins
                .map(|margin| margin.map(|length| length.for_dpi(dpi)));
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn resolve(
        self,
        elements: &[Element],
        styles: &mut [Style],
        main: &str,
        respect_embedded: bool,
        depths: &mut Depths,
    ) {
        self.visit(elements, main, respect_embedded, |part, language| {
            part.resolve(elements, styles, language, depths);
        });
    }

    fn visit(
        self,
        elements: &[Element],
        main: &str,
        respect_embedded: bool,
        mut apply: impl FnMut(Pending<'_>, &str),
    ) {
        if self.is_empty() {
            return;
        }
        let mut pending = self.0.into_iter().peekable();
        let mut ancestors: Vec<(usize, &str, Option<Pending<'_>>)> = Vec::new();
        for (index, element) in elements.iter().enumerate() {
            while ancestors
                .last()
                .is_some_and(|entry| Some(entry.0) != element.parent)
            {
                let (_, language, after) = ancestors.pop().unwrap();
                if let Some(after) = after {
                    apply(after, language);
                }
            }
            let inherited = ancestors.last().map_or(main, |entry| entry.1);
            let language = if respect_embedded {
                element.quote_language.as_deref().unwrap_or(inherited)
            } else {
                main
            };
            let mut after = None;
            while pending.peek().is_some_and(|part| part.host == index) {
                let part = pending.next().unwrap();
                match part.side {
                    Side::Before => apply(part, language),
                    Side::After => after = Some(part),
                }
            }
            ancestors.push((index, language, after));
        }
        for (_, language, after) in ancestors.into_iter().rev() {
            if let Some(after) = after {
                apply(after, language);
            }
        }
    }
}

impl Pending<'_> {
    fn resolve(
        self,
        elements: &[Element],
        styles: &mut [Style],
        language: &str,
        depths: &mut Depths,
    ) {
        let block = self.block;
        let text = expand(self.parts, &elements[self.host], |token, output| {
            depths.append(language, token, output);
        });
        if let (Some(text), Some(style)) = (text, self.style) {
            let pair = styles[self.host]
                .generated
                .get_or_insert_with(|| Arc::new([None, None]));
            Arc::make_mut(pair)[self.side as usize] = Some(Generated {
                text,
                style,
                block,
                inline_block: self.inline_block,
                margins: self.margins,
            });
        }
    }
}
