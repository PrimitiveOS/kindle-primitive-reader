// Copyright 2025 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::vec::Vec;

use crate::IndentOptions;
use crate::InlineBox;
use crate::layout::alignment::align;
use crate::layout::data::{LayoutData, LayoutItemKind};
use crate::layout::{
    ContentWidths, SpanMetrics, Style, alignment::Alignment, alignment::AlignmentOptions,
    line::Line, line_break::BreakLines,
};
use crate::style::Brush;

use core::cmp::Ordering;
use core::fmt;
use core::ops::Range;

/// Text layout.
///
/// The [`Debug`] implementation prints a compact summary by default.
/// The alternate form (`{:#?}`) formats the full underlying data.
///
/// [`Debug`]: core::fmt::Debug
#[derive(Clone)]
pub struct Layout<B: Brush> {
    pub(crate) data: LayoutData<B>,
}

impl<B: Brush> fmt::Debug for Layout<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            f.debug_struct("Layout").field("data", &self.data).finish()
        } else {
            f.debug_struct("Layout")
                .field("text_len", &self.data.text_len)
                .field("width", &self.data.width)
                .field("height", &self.data.height)
                .field("lines", &self.data.lines.len())
                .field("runs", &self.data.runs.len())
                .field("styles", &self.data.styles.len())
                .finish_non_exhaustive()
        }
    }
}

impl<B: Brush> Layout<B> {
    /// Creates an empty layout.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears the layout while retaining capacity.
    ///
    /// This clears underlying strong references to fonts, which would otherwise
    /// prevent those fonts from being freed until dropping or reusing this layout.
    pub fn clear(&mut self) {
        self.data.clear();
    }

    /// Returns the scale factor provided when creating the layout.
    pub fn scale(&self) -> f32 {
        self.data.scale
    }

    /// Returns the style collection for the layout.
    pub fn styles(&self) -> &[Style<B>] {
        &self.data.styles
    }

    /// The inherent metrics of the root span (in CSS terms, that is the metrics of the
    /// [root inline box](https://www.w3.org/TR/css-inline-3/#root-inline-box)).
    ///
    /// These are available once the layout is built, and will be `None` otherwise.
    /// The metric values come from the first available font and font size resolved
    /// from [`push_default`](crate::RangedBuilder::push_default).
    ///
    /// The motivating use case is placing bullet list markers - Blink uses the root
    /// span's ascent and descent for their location and size.
    pub fn root_span_metrics(&self) -> Option<SpanMetrics> {
        self.data.style_metrics.first().map(|it| SpanMetrics {
            ascent: it.ascent,
            descent: it.descent,
            x_height: it.x_height,
        })
    }

    /// Returns the length of the source text, in bytes.
    pub fn text_len(&self) -> usize {
        self.data.text_len
    }

    /// Returns the alignment that was applied to the layout by [`Layout::align`].
    ///
    /// Returns `None` if the layout has not been aligned since it was last built.
    pub fn alignment(&self) -> Option<Alignment> {
        self.data.alignment
    }

    /// The `max_advance` that was used to line break the `Layout`
    pub fn layout_max_advance(&self) -> f32 {
        self.data.layout_max_advance
    }

    /// Returns the computed width of the layout excluding the width of hanging whitespace.
    pub fn width(&self) -> f32 {
        self.data.width
    }

    /// Returns the computed width of the layout including the width of trailing whitespace.
    pub fn full_width(&self) -> f32 {
        self.data.full_width
    }

    /// Returns the y-offset of the baseline of the first line in the layout.
    /// Returns `None` if the layout is empty.
    pub fn first_baseline(&self) -> Option<f32> {
        self.lines().next().map(|line| line.metrics().baseline)
    }

    /// Returns the y-offset of the baseline of the last line in the layout.
    /// Returns `None` if the layout is empty.
    pub fn last_baseline(&self) -> Option<f32> {
        self.lines().next_back().map(|line| line.metrics().baseline)
    }

    /// Calculates the lower and upper bounds on the width of the layout. These
    /// are recalculated every time this method is called.
    ///
    /// This method currently may not return the correct results for
    /// mixed-direction text.
    pub fn calculate_content_widths(&self) -> ContentWidths {
        self.data.calculate_content_widths()
    }

    /// Returns the height of the layout.
    pub fn height(&self) -> f32 {
        self.data.height
    }

    /// Shift every line after the line containing `inline_box_id` by a
    /// bounded block-axis offset. This is used for source-mapped collapsed
    /// margins that cannot be represented by a nonnegative inline-box height.
    /// Returns the anchor line and effective offset after keeping the next
    /// line origin at least one layout unit below the anchor line origin.
    pub fn shift_lines_after_inline_box(
        &mut self,
        inline_box_id: u64,
        requested: f32,
    ) -> Option<(usize, f32)> {
        if !requested.is_finite() || requested >= 0.0 {
            return None;
        }
        let anchor = self.data.lines.iter().position(|line| {
            line.item_range.clone().any(|item_index| {
                let Some(item) = self.data.line_items.get(item_index) else {
                    return false;
                };
                matches!(item.kind, LayoutItemKind::InlineBox)
                    && self
                        .data
                        .inline_boxes
                        .get(item.index)
                        .is_some_and(|item| item.inline_box.id == inline_box_id)
            })
        });
        let Some(anchor) = anchor else {
            return None;
        };
        let Some(next) = self.data.lines.get(anchor + 1) else {
            return None;
        };
        let anchor_top = self.data.lines[anchor].metrics.block_min_coord;
        let next_top = next.metrics.block_min_coord;
        let offset = requested.max(anchor_top + 1.0 - next_top);
        if !offset.is_finite() || offset >= 0.0 {
            return None;
        }
        for line in &mut self.data.lines[anchor + 1..] {
            line.metrics.baseline += offset;
            line.metrics.block_min_coord += offset;
            line.metrics.block_max_coord += offset;
            line.metrics.content_block_min_coord += offset;
            line.metrics.content_block_max_coord += offset;
        }
        let visible_lines = self.data.lines.len()
            - self
                .data
                .lines
                .last()
                .is_some_and(|line| line.item_range.is_empty()) as usize;
        self.data.height = self.data.lines[..visible_lines]
            .iter()
            .map(|line| line.metrics.block_max_coord)
            .fold(0.0_f32, f32::max);
        Some((anchor, offset))
    }

    /// Shift every line after the line containing `inline_box_id` by the exact
    /// requested block-axis offset. Unlike `shift_lines_after_inline_box`,
    /// this permits overlap with the anchor line, as CSS negative margins do.
    /// The caller is responsible for limiting this to layouts where the inline
    /// box occupies its own line and for moving the box itself when required.
    pub fn shift_lines_after_inline_box_exact(
        &mut self,
        inline_box_id: u64,
        requested: f32,
    ) -> Option<(usize, f32)> {
        if !requested.is_finite() || requested >= 0.0 {
            return None;
        }
        let anchor = self.data.lines.iter().position(|line| {
            line.item_range.clone().any(|item_index| {
                let Some(item) = self.data.line_items.get(item_index) else {
                    return false;
                };
                matches!(item.kind, LayoutItemKind::InlineBox)
                    && self
                        .data
                        .inline_boxes
                        .get(item.index)
                        .is_some_and(|item| item.inline_box.id == inline_box_id)
            })
        })?;
        if anchor + 1 >= self.data.lines.len() {
            return None;
        }
        for line in &mut self.data.lines[anchor + 1..] {
            line.metrics.baseline += requested;
            line.metrics.block_min_coord += requested;
            line.metrics.block_max_coord += requested;
            line.metrics.content_block_min_coord += requested;
            line.metrics.content_block_max_coord += requested;
        }
        let visible_lines = self.data.lines.len()
            - self
                .data
                .lines
                .last()
                .is_some_and(|line| line.item_range.is_empty()) as usize;
        self.data.height = self.data.lines[..visible_lines]
            .iter()
            .map(|line| line.metrics.block_max_coord)
            .fold(0.0_f32, f32::max);
        Some((anchor, requested))
    }

    /// Shift one inline box along the block axis without shifting the other
    /// content on its line. This supports a collapsed gap immediately before
    /// a nested atomic box when that box shares the spacer's line.
    pub fn shift_inline_box(&mut self, inline_box_id: u64, offset: f32) -> Option<()> {
        if !offset.is_finite() {
            return None;
        }
        let boxed = self
            .data
            .inline_boxes
            .iter_mut()
            .find(|boxed| boxed.inline_box.id == inline_box_id)?;
        if matches!(
            boxed.inline_box.vertical_align.shift,
            crate::BaselineShift::Top | crate::BaselineShift::Bottom
        ) {
            return None;
        }
        boxed.baseline_offset -= offset;
        boxed.baseline_offset.is_finite().then_some(())
    }

    /// Returns the number of lines in the layout.
    pub fn len(&self) -> usize {
        self.data.lines.len()
    }

    /// Returns `true` if the layout is empty.
    pub fn is_empty(&self) -> bool {
        self.data.lines.is_empty()
    }

    /// Returns the line at the specified index.
    ///
    /// Returns `None` if the index is out of bounds, i.e. if it's
    /// not less than [`self.len()`](Self::len).
    pub fn get(&self, index: usize) -> Option<Line<'_, B>> {
        Some(Line {
            index: index as u32,
            layout: self,
            data: self.data.lines.get(index)?,
        })
    }

    /// Returns `true` if the dominant direction of the layout is right-to-left.
    pub fn is_rtl(&self) -> bool {
        self.data.base_level.is_rtl()
    }

    /// Iterator over inline boxes in text index order.
    pub fn inline_boxes(&self) -> impl ExactSizeIterator<Item = &InlineBox> + '_ {
        self.data.inline_boxes.iter().map(|b| &b.inline_box)
    }

    /// Mutable iterator over the inline boxes in text index order.
    pub fn inline_boxes_mut(&mut self) -> impl ExactSizeIterator<Item = &mut InlineBox> + '_ {
        self.data.inline_boxes.iter_mut().map(|b| &mut b.inline_box)
    }

    /// Returns an iterator over the lines in the layout.
    pub fn lines(
        &self,
    ) -> impl ExactSizeIterator<Item = Line<'_, B>> + DoubleEndedIterator + '_ + Clone {
        self.data
            .lines
            .iter()
            .enumerate()
            .map(move |(index, data)| Line {
                index: index as u32,
                layout: self,
                data,
            })
    }

    /// Return source ranges whose shaped atom advance meets a minimum fraction
    /// of the font size selected for that atom. This inspects shaped advances
    /// before line breaking, so callers can apply font-dependent text rules
    /// without first laying out an unbounded line.
    ///
    /// `candidates` must be sorted by source range. A candidate may be a
    /// prefix of an atom, for example when a combining selector is attached to
    /// a punctuation character.
    pub fn filter_shaped_atom_ranges_by_minimum_em_advance(
        &self,
        text: &str,
        candidates: &[Range<usize>],
        minimum_em_percent: u8,
    ) -> Vec<Range<usize>> {
        if !(1..=100).contains(&minimum_em_percent) || candidates.is_empty() {
            return Vec::new();
        }

        let mut selected = Vec::new();
        for (run_index, shaped_run) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(run_index as u32);
            for atom in slice.atoms_start() {
                let atom_range = slice.text_byte_range(atom.char_range());
                let candidate_index =
                    candidates.partition_point(|range| range.end <= atom_range.start);
                let Some(candidate) = candidates
                    .get(candidate_index)
                    .filter(|range| range.start == atom_range.start && range.end <= atom_range.end)
                else {
                    continue;
                };
                if text.get(candidate.clone()).is_none() {
                    continue;
                }
                let minimum_advance = shaped_run.font_size * f32::from(minimum_em_percent) / 100.0;
                if atom.advance() >= minimum_advance {
                    selected.push(candidate.clone());
                }
            }
        }
        selected.sort_unstable_by_key(|range| range.start);
        selected.dedup();
        selected
    }

    /// Mark shaped atoms as inter-character justification opportunities by
    /// exact source ranges. Call this after shaping and before line breaking.
    /// Existing opportunities are replaced so the source ranges remain the
    /// authoritative policy.
    pub fn set_cluster_justification_ranges(
        &mut self,
        text: &str,
        ranges: &[Range<usize>],
    ) -> bool {
        self.data.cluster_justification.clear();
        if ranges.is_empty() {
            return false;
        }

        let mut clusters = Vec::new();
        for (run_index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(run_index as u32);
            for atom in slice.atoms_start() {
                let atom_range = slice.text_byte_range(atom.char_range());
                if text.get(atom_range.clone()).is_none() {
                    continue;
                }
                let candidate_index = ranges.partition_point(|range| range.end <= atom_range.start);
                if ranges
                    .get(candidate_index)
                    .is_some_and(|range| range == &atom_range)
                {
                    clusters.push(atom.shaped_clusters_range().start as usize);
                }
            }
        }

        for cluster in clusters.iter().copied() {
            self.data.cluster_justification.resize(
                self.data.cluster_justification.len().max(cluster + 1),
                false,
            );
            self.data.cluster_justification[cluster] = true;
        }
        !clusters.is_empty()
    }

    /// Exclude exact source ranges from word-space and inter-character
    /// justification. Use for spaces whose width is fixed by source layout
    /// semantics. Call after shaping and before line breaking.
    pub fn set_cluster_justification_disabled_ranges(
        &mut self,
        text: &str,
        ranges: &[Range<usize>],
    ) -> bool {
        self.data.cluster_justification_disabled.clear();
        if ranges.is_empty() {
            return false;
        }

        let mut clusters = Vec::new();
        for (run_index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(run_index as u32);
            for atom in slice.atoms_start() {
                let atom_range = slice.text_byte_range(atom.char_range());
                if text.get(atom_range.clone()).is_none() {
                    continue;
                }
                let candidate_index = ranges.partition_point(|range| range.end <= atom_range.start);
                if ranges
                    .get(candidate_index)
                    .is_some_and(|range| range == &atom_range)
                {
                    clusters.push(atom.shaped_clusters_range().start as usize);
                }
            }
        }

        for cluster in clusters.iter().copied() {
            self.data.cluster_justification_disabled.resize(
                self.data
                    .cluster_justification_disabled
                    .len()
                    .max(cluster + 1),
                false,
            );
            self.data.cluster_justification_disabled[cluster] = true;
        }
        !clusters.is_empty()
    }

    /// Sets the text-indent for the layout.
    ///
    /// The indent is applied as a margin on the start edge of indented lines, reducing the
    /// available width for line breaking and offsetting content during alignment. Negative
    /// values cause the line to protrude beyond the start edge.
    ///
    /// This must be called before [`Layout::break_all_lines`] or [`Layout::break_lines`],
    /// and before [`Layout::align`].
    pub fn set_text_indent(&mut self, amount: f32, options: IndentOptions) {
        self.data.indent_amount = amount;
        self.data.indent_options = options;
    }

    /// Set text-indent and physical-inset overrides for mapped text ranges.
    ///
    /// Invalid, overlapping, out-of-order, or out-of-bounds ranges are ignored
    /// as a group. This must be called before line breaking.
    /// Measure content widths with whole-pixel glyph advances, matching a
    /// layout whose lines are fitted in CRE pixel mode.
    pub fn set_cre_pixel_content_widths(&mut self, enabled: bool) {
        self.data.cre_pixel_content_widths = enabled;
    }

    pub fn set_text_indent_ranges(&mut self, ranges: &[super::IndentRange]) {
        let valid = ranges.iter().all(|range| {
            range.range.start <= range.range.end
                && range.range.end <= self.data.text_len
                && range.amount.is_finite()
                && range.left_inset.is_finite()
                && range.right_inset.is_finite()
        }) && ranges
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start);
        self.data.indent_ranges.clear();
        if valid {
            self.data.indent_ranges.extend_from_slice(ranges);
        }
    }

    /// Keep `nowrap` when measuring intrinsic widths and prefer its unbroken runs.
    /// When a line would overflow, try their soft breaks before emergency breaks.
    pub fn set_wrap_nowrap_on_overflow(&mut self, enabled: bool) {
        self.data.wrap_nowrap_on_overflow = enabled;
    }

    /// Lay out a forced break that ends the text without the empty line after
    /// it, as CSS does for a final `<br>` in a block. Off by default: editors
    /// keep that line for the cursor.
    pub fn set_collapse_trailing_break(&mut self, enabled: bool) {
        self.data.collapse_trailing_break = enabled;
    }

    /// Keep simple raised or lowered text inside the existing root line box.
    /// Ink extents are preserved; call before line breaking.
    pub fn set_confine_shifted_text(&mut self, enabled: bool) {
        self.data.confine_shifted_text = enabled;
    }

    /// Returns line breaker to compute lines for the layout.
    pub fn break_lines(&mut self) -> BreakLines<'_, B> {
        self.data.punctuation_shifts.clear();
        self.data.punctuation_overflow = [0.0; 2];
        BreakLines::new(self)
    }

    /// Breaks all lines with the specified maximum advance.
    pub fn break_all_lines(&mut self, max_advance: Option<f32>) {
        self.break_lines()
            .break_remaining(max_advance.unwrap_or(f32::MAX));
    }

    /// Apply alignment to the layout.
    ///
    /// You must perform line breaking prior to aligning, through [`Layout::break_lines`] or
    /// [`Layout::break_all_lines`].
    ///
    /// If a finite `max_advance` is supplied to `Layout::break_all_lines` then that width will be applied
    /// relative to that width. Otherwise alignment will be applied relative to the width of the
    /// longest line as computed by line breaking.
    ///
    /// If line-specific `offset` and `max_advance` are set using the advanced methods on the `BreakLines`
    /// struct then each line will be aligned individually within its line box.
    pub fn align(&mut self, alignment: Alignment, options: AlignmentOptions) {
        align(&mut self.data, alignment, options, None, &[]);
    }

    /// Align justified lines using the supplied text and shaping-atom eligibility rule.
    /// On lines with large word gaps, allow tracking up to a percentage of each
    /// atom's font size. The supplied text must be the text this layout was built from.
    pub fn align_with_word_expansion(
        &mut self,
        alignment: Alignment,
        options: AlignmentOptions,
        text: &str,
        max_percent: u8,
        eligible: &impl Fn(&str) -> bool,
    ) {
        self.align_with_word_expansion_and_ranges(
            alignment,
            options,
            text,
            max_percent,
            eligible,
            &[],
        );
    }

    /// Align a layout with per-range overrides while preserving word expansion.
    ///
    /// `alignment_ranges` must be sorted, non-overlapping byte ranges in `text`.
    /// A line uses the range containing its first text byte. Lines outside the
    /// ranges use `alignment` and `options`.
    pub fn align_with_word_expansion_and_ranges(
        &mut self,
        alignment: Alignment,
        options: AlignmentOptions,
        text: &str,
        max_percent: u8,
        eligible: &impl Fn(&str) -> bool,
        alignment_ranges: &[super::AlignmentRange],
    ) {
        let expansion = (max_percent > 0).then_some(super::alignment::WordExpansion {
            text,
            max_percent: max_percent.min(20),
            eligible,
        });
        align(
            &mut self.data,
            alignment,
            options,
            expansion,
            alignment_ranges,
        );
    }

    /// Set optical edge shifts after line breaking and before alignment.
    /// The rule returns a percentage and whether an existing glyph overhang
    /// should suppress it. A discretionary candidate is an already chosen
    /// line-end hyphen, not an additional break opportunity.
    pub fn set_hanging_punctuation(
        &mut self,
        text: &str,
        caps: [f32; 2],
        rule: &impl Fn(core::ops::Range<usize>, super::MarginEdge, bool) -> (u8, bool),
    ) {
        self.data.punctuation_shifts = super::optical_margins::measure(self, text, caps, rule);
    }

    /// Largest applied left and right optical shifts after alignment.
    pub fn hanging_punctuation_overflow(&self) -> [f32; 2] {
        self.data.punctuation_overflow
    }

    /// Returns the index and `Line` object for the line containing the
    /// given byte `index` in the source text.
    pub(crate) fn line_for_byte_index(&self, index: usize) -> Option<(usize, Line<'_, B>)> {
        let line_index = self
            .data
            .lines
            .binary_search_by(|line| {
                if index < line.text_range.start {
                    Ordering::Greater
                } else if index >= line.text_range.end {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            })
            .ok()?;
        Some((line_index, self.get(line_index)?))
    }

    /// Returns the index and `Line` object for the line containing the
    /// given `offset`.
    ///
    /// The offset is specified in the direction orthogonal to line direction.
    /// For horizontal text, this is a vertical or y offset. If the offset is
    /// on a line boundary, it is considered to be contained by the later line.
    pub(crate) fn line_for_offset(&self, offset: f32) -> Option<(usize, Line<'_, B>)> {
        if offset < 0.0 {
            return Some((0, self.get(0)?));
        }
        let maybe_line_index = self.data.lines.binary_search_by(|line| {
            if offset < line.metrics.block_min_coord {
                Ordering::Greater
            } else if offset >= line.metrics.block_max_coord {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        });
        let line_index = match maybe_line_index {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        };
        Some((line_index, self.get(line_index)?))
    }
}

impl<B: Brush> Default for Layout<B> {
    fn default() -> Self {
        Self {
            data: LayoutData::default(),
        }
    }
}
