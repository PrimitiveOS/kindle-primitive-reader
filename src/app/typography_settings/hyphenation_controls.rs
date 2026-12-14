//! Stock-style hyphenation choices and a transactional draft for global limits.
use crate::TypographyLocale;
use crate::app::{Action, Item, Reader, Result, Screen};
use crate::hyphenation::{ALGORITHMIC_LIMITS, Dictionary, ENGLISH_LIMITS};
use crate::{HyphenationLimits, HyphenationMode, Settings};
use primitive_ui::RowAccessory;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Side {
    Left,
    Right,
}

impl Side {
    pub(in crate::app) fn title(self) -> &'static str {
        match self {
            Self::Left => "Letters before the break",
            Self::Right => "Letters after the break",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct LimitsDraft {
    limits: HyphenationLimits,
    defaults: HyphenationLimits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Command {
    ToggleEnabled,
    Method(HyphenationMode),
    Trust(bool),
    UserRules(bool),
    DefaultMethod(HyphenationMode),
    DefaultTrust(bool),
    Limits(Option<HyphenationLimits>),
}

const METHODS: [(HyphenationMode, &str); 3] = [
    (HyphenationMode::Automatic, "Hyphenation dictionary"),
    (HyphenationMode::Algorithmic, "Algorithmic hyphenation"),
    (HyphenationMode::Authored, "Soft hyphens only"),
];

impl Reader {
    fn current_hyphenation(&self) -> Option<Settings> {
        self.active
            .as_ref()
            .filter(|book| !book.reading.probe.is_vertical())
            .map(|book| book.reading.config.settings)
    }

    pub(in crate::app) fn hyphenation_items(&self) -> Vec<Item> {
        let Some(settings) = self.current_hyphenation() else {
            return Vec::new();
        };
        let mode = settings.hyphenation_mode();
        let enabled = mode != HyphenationMode::Off;
        let language = self
            .active
            .as_ref()
            .and_then(|book| book.reading.probe.main_language)
            .map(TypographyLocale::shaping_language);
        let dictionary = Dictionary::for_language(language);
        let fallback_dictionary = Dictionary::for_language_with_koreader_fallback(language);
        let english_fallback_active = fallback_dictionary == Some(Dictionary::American);
        let patterns_loaded = |patterns: &crate::user_hyphenation::OptionalPatterns| {
            matches!(
                patterns,
                crate::user_hyphenation::OptionalPatterns::Loaded(_)
            )
        };
        let armenian = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_armenian_language(book.reading.probe.main_language)
        });
        let armenian_patterns_loaded = patterns_loaded(&self.user_hyphenation.armenian);
        let zulu = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_zulu_language(book.reading.probe.main_language)
        });
        let zulu_patterns_loaded = patterns_loaded(&self.user_hyphenation.zulu);
        let serbian = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_serbian_language(book.reading.probe.main_language)
        });
        let serbian_patterns_loaded = language.is_some_and(|language| match language.script() {
            Some("Latn") => patterns_loaded(&self.user_hyphenation.serbian_latin),
            Some("Cyrl") => patterns_loaded(&self.user_hyphenation.serbian_cyrillic),
            None => {
                patterns_loaded(&self.user_hyphenation.serbian_latin)
                    || patterns_loaded(&self.user_hyphenation.serbian_cyrillic)
            }
            Some(_) => false,
        });
        let czech = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_czech_language(book.reading.probe.main_language)
        });
        let czech_patterns_loaded = patterns_loaded(&self.user_hyphenation.czech);
        let romanian = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_romanian_language(book.reading.probe.main_language)
        });
        let romanian_patterns_loaded = patterns_loaded(&self.user_hyphenation.romanian);
        let latvian = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_latvian_language(book.reading.probe.main_language)
        });
        let latvian_patterns_loaded = patterns_loaded(&self.user_hyphenation.latvian);
        let macedonian = self.active.as_ref().is_some_and(|book| {
            crate::hyphenation::is_macedonian_language(book.reading.probe.main_language)
        });
        let macedonian_patterns_loaded = patterns_loaded(&self.user_hyphenation.macedonian);
        let defaults = if settings.algorithmic_hyphenation {
            ALGORITHMIC_LIMITS
        } else if armenian && armenian_patterns_loaded {
            crate::HyphenationLimits { left: 1, right: 2 }
        } else if zulu && zulu_patterns_loaded {
            crate::HyphenationLimits { left: 2, right: 1 }
        } else if serbian && serbian_patterns_loaded
            || romanian && romanian_patterns_loaded
            || latvian && latvian_patterns_loaded
            || macedonian && macedonian_patterns_loaded
        {
            crate::HyphenationLimits { left: 2, right: 2 }
        } else {
            fallback_dictionary.map_or(ENGLISH_LIMITS, Dictionary::limits)
        };
        let limits = settings.hyphenation_limits.unwrap_or(defaults);
        let draft = LimitsDraft { limits, defaults };
        let optional = |action| if enabled { action } else { Action::Heading };
        let mut items = vec![
            Item::new(
                "Enable hyphenation",
                Action::Hyphenation(Command::ToggleEnabled),
            ),
            Item::new(
                "Hyphenation limits",
                optional(Action::Show(Screen::HyphenationLimits(draft))),
            )
            .detail(if settings.hyphenation_limits.is_some() {
                format!("{} before · {} after", limits.left, limits.right)
            } else {
                format!("Language defaults · {} / {}", limits.left, limits.right)
            }),
            Item::new(
                "Trust soft hyphens",
                if enabled && mode != HyphenationMode::Authored {
                    Action::Hyphenation(Command::Trust(!settings.trust_soft_hyphens))
                } else {
                    Action::Heading
                },
            )
            .detail(if mode == HyphenationMode::Authored {
                "Always on in Soft hyphens only"
            } else {
                "Prefer publisher breaks when they fit"
            }),
        ];
        items.push(Item::new(
            "Custom hyphenation rules",
            optional(Action::Hyphenation(Command::UserRules(
                !self.user_hyphenation.enabled,
            ))),
        ));
        items.extend(METHODS.map(|(method, title)| {
            let item = Item::new(
                title,
                optional(Action::Hyphenation(Command::Method(method))),
            );
            if method == HyphenationMode::Automatic {
                let name = if armenian {
                    match &self.user_hyphenation.armenian {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Armenian patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Armenian file missing"
                            } else {
                                "Armenian file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Armenian file invalid"
                            } else {
                                "Armenian file invalid · no script fallback"
                            }
                        }
                    }
                } else if zulu {
                    match &self.user_hyphenation.zulu {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Zulu patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Zulu file missing"
                            } else {
                                "Zulu file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Zulu file invalid"
                            } else {
                                "Zulu file invalid · no script fallback"
                            }
                        }
                    }
                } else if serbian {
                    if serbian_patterns_loaded {
                        "Serbian patterns loaded · see per-script file status"
                    } else if english_fallback_active {
                        "US fallback for Latin · see Serbian file status"
                    } else {
                        "Serbian files missing · no script fallback"
                    }
                } else if czech {
                    match &self.user_hyphenation.czech {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Czech patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Czech file missing"
                            } else {
                                "Czech file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Czech file invalid"
                            } else {
                                "Czech file invalid · no script fallback"
                            }
                        }
                    }
                } else if romanian {
                    match &self.user_hyphenation.romanian {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Romanian patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Romanian file missing"
                            } else {
                                "Romanian file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Romanian file invalid"
                            } else {
                                "Romanian file invalid · no script fallback"
                            }
                        }
                    }
                } else if latvian {
                    match &self.user_hyphenation.latvian {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Latvian patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Latvian file missing"
                            } else {
                                "Latvian file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Latvian file invalid"
                            } else {
                                "Latvian file invalid · no script fallback"
                            }
                        }
                    }
                } else if dictionary == Some(Dictionary::French) {
                    match &self.user_hyphenation.french {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "French override loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            "French built-in · override missing"
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            "French built-in · override invalid"
                        }
                    }
                } else if dictionary == Some(Dictionary::Polish) {
                    match &self.user_hyphenation.polish {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Polish override loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            "Polish built-in · override missing"
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            "Polish built-in · override invalid"
                        }
                    }
                } else if macedonian {
                    match &self.user_hyphenation.macedonian {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Macedonian patterns loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            if english_fallback_active {
                                "US fallback for Latin · Macedonian file missing"
                            } else {
                                "Macedonian file missing · no script fallback"
                            }
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            if english_fallback_active {
                                "US fallback for Latin · Macedonian file invalid"
                            } else {
                                "Macedonian file invalid · no script fallback"
                            }
                        }
                    }
                } else if dictionary == Some(Dictionary::PortugueseBrazil) {
                    match &self.user_hyphenation.brazilian {
                        crate::user_hyphenation::OptionalPatterns::Loaded(_) => {
                            "Brazilian Portuguese override loaded"
                        }
                        crate::user_hyphenation::OptionalPatterns::Missing => {
                            "Portuguese fallback · override missing"
                        }
                        crate::user_hyphenation::OptionalPatterns::Invalid => {
                            "Portuguese fallback · override invalid"
                        }
                    }
                } else {
                    if dictionary.is_none() && fallback_dictionary == Some(Dictionary::American) {
                        "US fallback for Latin-script text"
                    } else {
                        dictionary.map_or("No dictionary for the main language", Dictionary::label)
                    }
                };
                if mode == method {
                    item.detail(format!("Selected · {name}"))
                } else {
                    item.detail(name)
                }
            } else if mode == method {
                item.detail("Selected")
            } else {
                item
            }
        }));
        if armenian {
            items.push(
                Item::new("Armenian pattern file", Action::Heading)
                    .detail("Copy hyph-hy.tex to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if zulu {
            items.push(
                Item::new("Zulu pattern file", Action::Heading)
                    .detail("Copy hyph-zu.dic to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if serbian {
            let status = |patterns: &crate::user_hyphenation::OptionalPatterns| match patterns {
                crate::user_hyphenation::OptionalPatterns::Loaded(_) => "Loaded",
                crate::user_hyphenation::OptionalPatterns::Missing => "Missing",
                crate::user_hyphenation::OptionalPatterns::Invalid => "Invalid",
            };
            items.push(
                Item::new("Serbian Latin patterns", Action::Heading).detail(format!(
                    "{} · reader/data/hyphenation/hyph-sr-latn.dic",
                    status(&self.user_hyphenation.serbian_latin)
                )),
            );
            items.push(
                Item::new("Serbian Cyrillic patterns", Action::Heading).detail(format!(
                    "{} · reader/data/hyphenation/hyph-sr-cyrl.dic",
                    status(&self.user_hyphenation.serbian_cyrillic)
                )),
            );
        }
        if czech {
            items.push(
                Item::new("Czech pattern file", Action::Heading)
                    .detail("Copy hyph-cs.tex to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if romanian {
            items.push(
                Item::new("Romanian pattern file", Action::Heading)
                    .detail("Copy hyph-ro.tex to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if latvian {
            items.push(
                Item::new("Latvian pattern file", Action::Heading)
                    .detail("Copy hyph-lv.tex to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if dictionary == Some(Dictionary::French) {
            items.push(
                Item::new("French pattern override", Action::Heading)
                    .detail("Copy french.pattern to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if dictionary == Some(Dictionary::Polish) {
            items.push(
                Item::new("Polish pattern override", Action::Heading)
                    .detail("Copy polish.pattern to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if macedonian {
            items.push(
                Item::new("Macedonian pattern file", Action::Heading)
                    .detail("Copy hyph-mk.tex to reader/data/hyphenation, then reopen Reader"),
            );
        }
        if dictionary == Some(Dictionary::PortugueseBrazil) {
            items.push(
                Item::new("Brazilian Portuguese patterns", Action::Heading)
                    .detail("Copy hyph-pt-br.dic to reader/data/hyphenation, then reopen Reader"),
            );
        }
        let defaults = self
            .controls
            .hyphenation_default
            .unwrap_or(HyphenationMode::Automatic);
        items.push(
            Item::new(
                "Defaults for new books",
                Action::Show(Screen::HyphenationDefaults),
            )
            .detail(defaults.label()),
        );
        items
    }

    pub(in crate::app) fn hyphenation_defaults_items(&self) -> Vec<Item> {
        let current = self
            .controls
            .hyphenation_default
            .unwrap_or(HyphenationMode::Automatic);
        let trust = self.controls.trust_soft_hyphens_default.unwrap_or(false);
        let mut items = Vec::from(METHODS.map(|(mode, label)| {
            let item = Item::new(label, Action::Hyphenation(Command::DefaultMethod(mode)));
            if mode == current {
                item.detail("Selected")
            } else {
                item
            }
        }));
        let off = Item::new(
            "Off",
            Action::Hyphenation(Command::DefaultMethod(HyphenationMode::Off)),
        );
        items.push(if current == HyphenationMode::Off {
            off.detail("Selected")
        } else {
            off
        });
        items.push(
            Item::new(
                "Trust soft hyphens",
                Action::Hyphenation(Command::DefaultTrust(!trust)),
            )
            .detail("Apply when opening a new book"),
        );
        items
    }

    pub(in crate::app) fn hyphenation_limit_items(&self, draft: LimitsDraft) -> Vec<Item> {
        vec![
            Item::new(
                Side::Left.title(),
                Action::Show(Screen::HyphenationLimitValue(draft, Side::Left)),
            )
            .detail(draft.limits.left.to_string()),
            Item::new(
                Side::Right.title(),
                Action::Show(Screen::HyphenationLimitValue(draft, Side::Right)),
            )
            .detail(draft.limits.right.to_string()),
            Item::new(
                "Apply to all books",
                Action::Hyphenation(Command::Limits(
                    (draft.limits != draft.defaults).then_some(draft.limits),
                )),
            ),
            Item::new(
                "Use language defaults",
                Action::Hyphenation(Command::Limits(None)),
            )
            .detail(format!(
                "{} before · {} after",
                draft.defaults.left, draft.defaults.right
            )),
        ]
    }

    pub(in crate::app) fn hyphenation_limit_values(
        &self,
        draft: LimitsDraft,
        side: Side,
    ) -> Vec<Item> {
        (1..=10)
            .map(|value| {
                let mut next = draft;
                let before = match side {
                    Side::Left => std::mem::replace(&mut next.limits.left, value),
                    Side::Right => std::mem::replace(&mut next.limits.right, value),
                };
                let item = Item::new(
                    value.to_string(),
                    Action::Show(Screen::HyphenationLimits(next)),
                );
                if value == before {
                    item.detail("Selected")
                } else {
                    item
                }
            })
            .collect()
    }

    pub(in crate::app) fn hyphenation_accessory(&self, command: Command) -> RowAccessory {
        match command {
            Command::ToggleEnabled => RowAccessory::Toggle(
                self.current_hyphenation()
                    .is_some_and(|settings| !settings.disable_soft_hyphens),
            ),
            Command::Trust(next) | Command::DefaultTrust(next) | Command::UserRules(next) => {
                RowAccessory::Toggle(!next)
            }
            _ => RowAccessory::None,
        }
    }

    pub(in crate::app) fn activate_hyphenation(&mut self, command: Command) -> Result<()> {
        match command {
            Command::UserRules(enabled) => self.set_user_hyphenation(enabled)?,
            Command::DefaultMethod(mode) => {
                self.activate(Action::SetReadingControls(
                    crate::reading_controls::ReadingControls {
                        hyphenation_default: Some(mode),
                        ..self.controls
                    },
                ))?;
            }
            Command::DefaultTrust(trust) => {
                self.activate(Action::SetReadingControls(
                    crate::reading_controls::ReadingControls {
                        trust_soft_hyphens_default: Some(trust),
                        ..self.controls
                    },
                ))?;
            }
            Command::Limits(limits) => {
                if limits.is_some_and(|value| !value.valid()) {
                    return Err("Enter 1 to 10 letters for each hyphenation limit".into());
                }
                self.activate(Action::SetReadingControls(
                    crate::reading_controls::ReadingControls {
                        hyphenation_limits: limits,
                        ..self.controls
                    },
                ))?;
                self.show(Screen::HyphenationOptions);
            }
            Command::ToggleEnabled | Command::Method(_) | Command::Trust(_) => {
                let mut settings = self
                    .current_hyphenation()
                    .ok_or("Open a horizontal book first")?;
                match command {
                    Command::ToggleEnabled => {
                        settings.disable_soft_hyphens = !settings.disable_soft_hyphens
                    }
                    Command::Method(method) => settings = settings.with_hyphenation(method),
                    Command::Trust(trust) => settings.trust_soft_hyphens = trust,
                    _ => unreachable!(),
                }
                let mut preferences = self.current_text_preferences()?;
                preferences.record_hyphenation(settings);
                self.apply_text_profile(preferences)?;
                self.show(Screen::HyphenationOptions);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
