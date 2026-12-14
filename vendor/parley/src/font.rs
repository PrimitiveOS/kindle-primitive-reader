// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use fontique::Collection;

/// Reader-controlled per-face font sizing applied while shaping glyph runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontSizeAdjustments {
    /// Match fallback faces to the primary face's x-height when metadata allows it.
    pub adjust_fallback_sizes: bool,
    /// Scale fixed-pitch faces by this percentage; 100 leaves their size unchanged.
    pub monospace_scaling_percent: u8,
}

impl Default for FontSizeAdjustments {
    fn default() -> Self {
        Self {
            adjust_fallback_sizes: false,
            monospace_scaling_percent: 100,
        }
    }
}

use fontique::SourceCache;

/// A font database/cache (wrapper around a Fontique [`Collection`] and [`SourceCache`]).
///
/// This type is designed to be a global resource with only one per-application (or per-thread).
#[derive(Default, Clone)]
pub struct FontContext {
    pub collection: Collection,
    pub source_cache: SourceCache,
}

impl FontContext {
    /// Create a new `FontContext`, discovering system fonts if available.
    pub fn new() -> Self {
        Self::default()
    }
}
