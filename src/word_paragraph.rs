//! Source-address-preserving Word paragraph layout annotations.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alignment {
    Left,
    Center,
    Right,
    Justify,
    Start,
    End,
}

impl Alignment {
    fn css(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::Justify => "justify",
            Self::Start => "start",
            Self::End => "end",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Properties {
    pub alignment: Option<Alignment>,
    pub page_break_before: Option<bool>,
    pub keep_next: Option<bool>,
    pub suppress_auto_hyphens: Option<bool>,
}

impl Properties {
    /// Fill unset values from the nearest inherited paragraph style.
    pub(crate) fn inherit(&mut self, inherited: Self) {
        if self.alignment.is_none() {
            self.alignment = inherited.alignment;
        }
        if self.page_break_before.is_none() {
            self.page_break_before = inherited.page_break_before;
        }
        if self.keep_next.is_none() {
            self.keep_next = inherited.keep_next;
        }
        if self.suppress_auto_hyphens.is_none() {
            self.suppress_auto_hyphens = inherited.suppress_auto_hyphens;
        }
    }

    /// Direct paragraph properties replace inherited scalar values.
    pub(crate) fn overlay(&mut self, direct: Self) {
        if direct.alignment.is_some() {
            self.alignment = direct.alignment;
        }
        if direct.page_break_before.is_some() {
            self.page_break_before = direct.page_break_before;
        }
        if direct.keep_next.is_some() {
            self.keep_next = direct.keep_next;
        }
        if direct.suppress_auto_hyphens.is_some() {
            self.suppress_auto_hyphens = direct.suppress_auto_hyphens;
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        self.alignment.is_none()
            && self.page_break_before.is_none()
            && self.keep_next.is_none()
            && self.suppress_auto_hyphens.is_none()
    }

    pub(crate) fn css(self) -> String {
        let mut css = String::new();
        if let Some(alignment) = self.alignment {
            css.push_str("text-align:");
            css.push_str(alignment.css());
            css.push(';');
        }
        if let Some(page_break_before) = self.page_break_before {
            css.push_str("page-break-before:");
            css.push_str(if page_break_before {
                "always;"
            } else {
                "auto;"
            });
        }
        if let Some(keep_next) = self.keep_next {
            css.push_str("page-break-after:");
            css.push_str(if keep_next { "avoid;" } else { "auto;" });
        }
        if let Some(suppress) = self.suppress_auto_hyphens {
            css.push_str(if suppress {
                "hyphens:none;"
            } else {
                "hyphens:auto;"
            });
        }
        css
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GeneratedStyle {
    pub paragraph: usize,
    pub properties: Properties,
}
