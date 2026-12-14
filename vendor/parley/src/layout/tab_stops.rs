// Required Notice: Copyright (C) 2026 Doan Nguyen (https://github.com/DoanNguyenTrong/kindle-primitive)
// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0

//! Bounded numeric and fixed-length tab stops using line and hit geometry.
use super::spacing::{EffectiveSpacing, Gaps, Justification};
use crate::{Brush, Layout};
use alloc::{vec, vec::Vec};
use core::ops::Range;

const MAX_BYTES: usize = 16 * 1024;
const MAX_TABS: usize = 256;

/// A CSS tab interval selected by a source byte range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabStopSize {
    /// Fixed advance in layout pixels.
    Length(f32),
    /// A multiple of the shaped space advance.
    Spaces(f32),
}

struct AtomMeasure {
    start: usize,
    end: usize,
    cluster: usize,
    run_index: usize,
    advance: f32,
}

impl<B: Brush> Layout<B> {
    /// Apply numeric tab stops only to a complete, unwrapped, simple layout
    /// whose shaped runs through the last tab follow the paragraph's inline
    /// direction. A mixed-direction suffix after that tab is safe because it
    /// cannot change the tab's inline-start distance. Returns false without
    /// changing spacing when earlier bidi ordering, source-to-atom mapping, or
    /// per-run font metrics are ambiguous.
    pub fn set_simple_tab_stops(&mut self, text: &str, width: f32, spaces: f32) -> bool {
        if !spaces.is_finite() || !(0.0..=32.0).contains(&spaces) {
            return false;
        }
        self.set_tab_stops_inner(text, width, Some(spaces), None, None, None)
    }

    /// Apply a fixed CSS length interval between tab stops. The caller resolves
    /// the length against the paragraph's font and render DPI.
    pub fn set_tab_stops_with_step(&mut self, text: &str, width: f32, step: f32) -> bool {
        if !step.is_finite() || !(0.0..=4096.0).contains(&step) {
            return false;
        }
        self.set_tab_stops_inner(text, width, None, Some(step), None, None)
    }

    /// Apply fixed CSS tab intervals selected by source byte range. Ranges must
    /// be sorted and non-overlapping; every tab must be fully covered by one.
    pub fn set_tab_stops_with_ranges(
        &mut self,
        text: &str,
        width: f32,
        fixed_steps: &[(Range<usize>, f32)],
    ) -> bool {
        self.set_tab_stops_inner(text, width, None, None, Some(fixed_steps), None)
    }

    /// Apply fixed or space-count CSS tab intervals selected by source range.
    /// Ranges must be sorted, non-overlapping, and cover each tab completely.
    pub fn set_tab_stops_with_css_ranges(
        &mut self,
        text: &str,
        width: f32,
        css_steps: &[(Range<usize>, TabStopSize)],
    ) -> bool {
        self.set_tab_stops_inner(text, width, None, None, None, Some(css_steps))
    }

    fn set_tab_stops_inner(
        &mut self,
        text: &str,
        width: f32,
        spaces: Option<f32>,
        fixed_step: Option<f32>,
        fixed_steps: Option<&[(Range<usize>, f32)]>,
        css_steps: Option<&[(Range<usize>, TabStopSize)]>,
    ) -> bool {
        let mut mode_count = 0;
        if spaces.is_some() {
            mode_count += 1;
        }
        if fixed_step.is_some() {
            mode_count += 1;
        }
        if fixed_steps.is_some() {
            mode_count += 1;
        }
        if css_steps.is_some() {
            mode_count += 1;
        }
        if mode_count != 1
            || text.len() > MAX_BYTES
            || !text.contains('\t')
            || !width.is_finite()
            || width <= 0.0
            || text
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
            || !self.data.inline_boxes.is_empty()
            || !self.data.fast_pair_gaps.is_empty()
            || self.data.space_shrink.iter().any(|value| *value != 0.0)
            || self
                .data
                .space_shrink_forced
                .iter()
                .any(|value| *value != 0.0)
            || self
                .data
                .space_shrink_line_start
                .iter()
                .flatten()
                .any(|(capacity, _, forced)| *capacity > 0.0 || *forced > 0.0)
            || self
                .data
                .space_shrink_line_end
                .iter()
                .flatten()
                .any(|(capacity, _, forced)| *capacity > 0.0 || *forced > 0.0)
        {
            return false;
        }
        if let Some(fixed_steps) = fixed_steps {
            if fixed_steps.is_empty() || fixed_steps.len() > MAX_BYTES {
                return false;
            }
            let mut previous_end = 0;
            for (range, step) in fixed_steps {
                if range.start < previous_end
                    || range.start >= range.end
                    || range.end > text.len()
                    || !text.is_char_boundary(range.start)
                    || !text.is_char_boundary(range.end)
                    || !step.is_finite()
                    || !(0.0..=4096.0).contains(step)
                {
                    return false;
                }
                previous_end = range.end;
            }
        }
        if let Some(css_steps) = css_steps {
            if css_steps.is_empty() || css_steps.len() > MAX_BYTES {
                return false;
            }
            let mut previous_end = 0;
            for (range, size) in css_steps {
                let valid_size = match size {
                    TabStopSize::Length(step) => step.is_finite() && (0.0..=4096.0).contains(step),
                    TabStopSize::Spaces(spaces) => {
                        spaces.is_finite() && (0.0..=32.0).contains(spaces)
                    }
                };
                if range.start < previous_end
                    || range.start >= range.end
                    || range.end > text.len()
                    || !text.is_char_boundary(range.start)
                    || !text.is_char_boundary(range.end)
                    || !valid_size
                {
                    return false;
                }
                previous_end = range.end;
            }
        }
        // Numeric-space stops use probes from the shaped run containing each
        // tab. Fixed CSS lengths do not depend on glyph measurements.
        let needs_numeric_space = spaces.is_some()
            || css_steps.is_some_and(|steps| {
                steps
                    .iter()
                    .any(|(_, size)| matches!(size, TabStopSize::Spaces(_)))
            });
        if self.data.runs.is_empty() {
            return false;
        }
        // Accumulating source-order advances gives distance from inline-start
        // for homogeneous text in either direction. A mixed-direction suffix
        // after the final tab does not affect that tab's coordinate, but a
        // reordered run before or inside any tab would make the prefix sum
        // ambiguous and must stay on the caller's regular layout path.
        let paragraph_is_rtl = self.is_rtl();
        let mut atoms = Vec::new();
        let mut tab_runs = vec![false; self.data.shaped_text.runs().len()];
        for (index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let Some(run) = self.data.runs.get(index) else {
                return false;
            };
            let slice = self.data.shaped_text.run_slice(index as u32);
            let spacing =
                EffectiveSpacing::new(run.spacing, Justification::NONE, &self.data.cluster_spacing);
            for atom in slice.atoms_start() {
                let bytes = slice.text_byte_range(atom.char_range());
                let Some(source) = text.get(bytes.clone()) else {
                    return false;
                };
                let advance = spacing.atom_advance(&atom);
                if !advance.is_finite() || advance < 0.0 || bytes.start >= bytes.end {
                    return false;
                }
                if (source.contains('\t')
                    && (source != "\t" || atom.shaped_clusters_range().len() != 1))
                    || (source.contains('\n') && (source != "\n" || advance.abs() > 0.01))
                {
                    return false;
                }
                atoms.push(AtomMeasure {
                    start: bytes.start,
                    end: bytes.end,
                    cluster: atom.shaped_clusters_range().start as usize,
                    run_index: index,
                    advance,
                });
                if source == "\t" {
                    tab_runs[index] = true;
                }
                if atoms.len() > MAX_BYTES {
                    return false;
                }
            }
        }
        if needs_numeric_space
            && tab_runs.iter().enumerate().any(|(index, has_tab)| {
                *has_tab
                    && self
                        .data
                        .runs
                        .get(index)
                        .is_none_or(|run| run.has_mixed_style_atoms)
            })
        {
            return false;
        }
        atoms.sort_unstable_by_key(|atom| atom.start);
        let Some(last_tab_start) = text.rfind('\t') else {
            return false;
        };
        if atoms
            .iter()
            .take_while(|atom| atom.start <= last_tab_start)
            .any(|atom| {
                self.data
                    .shaped_text
                    .runs()
                    .get(atom.run_index)
                    .is_none_or(|run| run.bidi_level.is_rtl() != paragraph_is_rtl)
            })
        {
            return false;
        }
        let mut cursor = 0usize;
        let mut x = 0.0f32;
        let mut changes = Vec::new();
        for atom in atoms {
            if atom.start != cursor || atom.end > text.len() {
                return false;
            }
            cursor = atom.end;
            let Some(source) = text.get(atom.start..atom.end) else {
                return false;
            };
            match source {
                "\n" => x = 0.0,
                "\t" => {
                    let (step, zero_for_tab) = if let Some(step) = fixed_step {
                        (step, None)
                    } else if let Some(fixed_steps) = fixed_steps {
                        let index = fixed_steps
                            .partition_point(|(range, _)| range.end <= atom.start);
                        let Some((range, step)) = fixed_steps.get(index).filter(|(range, _)| {
                            range.start <= atom.start && atom.end <= range.end
                        }) else {
                            return false;
                        };
                        (*step, None)
                    } else if let Some(css_steps) = css_steps {
                        let index = css_steps
                            .partition_point(|(range, _)| range.end <= atom.start);
                        let Some((_, size)) = css_steps.get(index).filter(|(range, _)| {
                            range.start <= atom.start && atom.end <= range.end
                        }) else {
                            return false;
                        };
                        match size {
                            TabStopSize::Length(step) => (*step, None),
                            TabStopSize::Spaces(spaces) => {
                                let Some((zero, space)) =
                                    self.numeric_tab_metrics(atom.run_index)
                                else {
                                    return false;
                                };
                                (space * spaces, Some(zero))
                            }
                        }
                    } else if let Some(spaces) = spaces {
                        let Some((zero, space)) = self.numeric_tab_metrics(atom.run_index) else {
                            return false;
                        };
                        (space * spaces, Some(zero))
                    } else {
                        (0.0, None)
                    };
                    let mut advance = if step == 0.0 {
                        0.0
                    } else {
                        ((x / step).floor() + 1.0) * step - x
                    };
                    if step > 0.0 && zero_for_tab.is_some_and(|ch| advance < ch * 0.5) {
                        advance += step;
                    }
                    if !advance.is_finite() || advance < 0.0 {
                        return false;
                    }
                    x += advance;
                    changes.push((atom.cluster, advance - atom.advance));
                    if changes.len() > MAX_TABS {
                        return false;
                    }
                }
                _ => x += atom.advance,
            }
            if !x.is_finite() || x > width {
                return false;
            }
        }
        if cursor != text.len() || changes.is_empty() {
            return false;
        }
        for (cluster, delta) in changes {
            self.data
                .cluster_spacing
                .resize(self.data.cluster_spacing.len().max(cluster + 1), Gaps::ZERO);
            let gaps = &mut self.data.cluster_spacing[cluster];
            if paragraph_is_rtl {
                // Gaps are stored in visual order: logical-after in an RTL
                // run is the cluster's visual-left edge.
                gaps.before += delta;
            } else {
                gaps.after += delta;
            }
        }
        true
    }

    fn numeric_tab_metrics(&self, run_index: usize) -> Option<(f32, f32)> {
        let (zero, space) = self.data.shaped_tab_metrics.get(run_index)?;
        let spacing = self.data.runs.get(run_index)?.spacing;
        let zero = (*zero)? + spacing.letter;
        let space = (*space)? + spacing.letter + spacing.word;
        let zero = zero.is_finite().then_some(zero)?;
        let space = space.is_finite().then_some(space)?;
        let zero = (zero > 0.0).then_some(zero)?;
        let space = (space > 0.0).then_some(space)?;
        Some((zero, space))
    }
}
