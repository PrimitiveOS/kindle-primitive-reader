// Copyright 2026 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Reader width reductions used by line fitting and CJK punctuation shaping.
use super::line::{Line, LineItem, PositionedLayoutItem};
use super::spacing::Gaps;
use crate::layout::Cluster;
use crate::{Brush, InlineBoxKind, Layout, WhiteSpaceCollapse};
use ab_glyph_rasterizer::{Rasterizer, point};
use alloc::vec::Vec;
use core::ops::Range;
use icu_properties::{CodePointMapData, CodePointMapDataBorrowed, props::Script};
use kurbo::{BezPath, Join, PathEl, Point as CurvePoint, Shape, Stroke, StrokeOpts};
use parley_engine::Glyph;
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{
        DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target,
    },
};
use smallvec::SmallVec;

/// Separate adjacent source text-node words when their ink crosses at the
/// boundary. The pass runs after line breaking and before alignment, and stores
/// its added advance in shared cluster geometry so painting, caret movement,
/// selection, and hit testing use the same positions.
///
impl<B: Brush> Layout<B> {
    pub fn correct_word_boundary_collisions(
        &mut self,
        text: &str,
        source_text_nodes: &[Range<usize>],
        protected: &[Range<usize>],
        kerning_enabled: bool,
        font_weight_strength: impl Fn(&crate::FontData, f32, f32) -> f32,
        hinting_engine: Option<Engine>,
    ) -> bool {
        self.correct_word_boundary_collisions_with_preformatted(
            text,
            source_text_nodes,
            protected,
            &[],
            kerning_enabled,
            font_weight_strength,
            hinting_engine,
        )
    }

    /// As [`Self::correct_word_boundary_collisions`], while preserving
    /// CRE's per-word preformatted rule: a boundary is skipped only when both
    /// adjacent source words are preformatted. Preformatted spaces remain
    /// ineligible as shrink capacity.
    pub fn correct_word_boundary_collisions_with_preformatted(
        &mut self,
        text: &str,
        source_text_nodes: &[Range<usize>],
        protected: &[Range<usize>],
        preformatted: &[Range<usize>],
        kerning_enabled: bool,
        font_weight_strength: impl Fn(&crate::FontData, f32, f32) -> f32,
        hinting_engine: Option<Engine>,
    ) -> bool {
        if !kerning_enabled || self.data.lines.is_empty() || self.data.alignment.is_some() {
            return false;
        }
        // Corrections only apply where two different source text nodes meet.
        if source_text_nodes.len() < 2 {
            return false;
        }

        let mut spacing = Vec::<(usize, f32)>::new();
        let mut line_advances = alloc::vec![0.0; self.data.lines.len()];
        let mut duplicate_hyphen_corrections = alloc::vec![0.0; self.data.lines.len()];
        let mut line_shrink_additions =
            alloc::vec![Vec::<(u32, f32)>::new(); self.data.lines.len()];
        let scripts = CodePointMapData::<Script>::new();
        for (line_index, line) in self.lines().enumerate() {
            if !line.data.max_advance.is_finite() {
                continue;
            }
            let metrics = line.metrics();
            let free = metrics.inline_max_coord
                - metrics.inline_min_coord
                - metrics.indent
                - metrics.advance
                + metrics.hanging_advance;
            if !free.is_finite() {
                continue;
            }
            if line.data.leading_duplicate_hyphen.is_none()
                && line_runs_share_one_source_text_node(&line, source_text_nodes)
            {
                // Every cluster sits in one source text node: no boundary
                // on this line can be corrected.
                #[cfg(debug_assertions)]
                {
                    let mut seen = None;
                    for item in line.items_nonpositioned() {
                        if let LineItem::Run(run) = item {
                            for cluster in run.visual_clusters() {
                                let node =
                                    source_text_node_index(source_text_nodes, &cluster.text_range());
                                debug_assert!(
                                    !distinct_source_text_nodes(seen, node),
                                    "a single-node line held two source text nodes"
                                );
                                seen = seen.or(node);
                            }
                        }
                    }
                }
                continue;
            }
            // The non-positioned iterator contains only source-owned clusters.
            // Keep the repeated source hyphen in the visual word sequence so
            // source-node boundaries beside either synthetic line edge can be
            // corrected using the same ink geometry as ordinary glyphs.
            let duplicate_glyph = line.data.leading_duplicate_hyphen.and_then(|hyphen| {
                repeated_hyphen_boundary_glyph(&line, hyphen, source_text_nodes, &scripts, text)
            });
            let duplicate_prefix = line
                .data
                .leading_duplicate_hyphen
                .filter(|hyphen| !hyphen.rtl)
                .map_or(0.0, |hyphen| hyphen.advance);
            let mut inline = metrics.inline_min_coord + metrics.offset + duplicate_prefix;
            let mut visual_words: Vec<VisualWord<'_, B>> = Vec::new();
            let mut current_word: Vec<BoundaryGlyph<'_, B>> = Vec::new();
            let mut current_word_spaces_before = Vec::new();
            let mut pending_spaces_after = Vec::new();
            let mut segment = 0usize;
            if let Some(glyph) = duplicate_glyph
                .as_ref()
                .filter(|glyph| !glyph.cluster.run().is_rtl())
                .cloned()
            {
                current_word.push(glyph);
            }
            for item in line.items_nonpositioned() {
                match item {
                    LineItem::InlineBox(inline_box) => {
                        if inline_box.kind.is_in_flow() {
                            inline += inline_box.width;
                        }
                        // Zero-sized in-flow anchors (for example, an
                        // annotation target) do not interrupt the rendered
                        // text edge. Keep the source-node collision pass
                        // connected across them. A box with any visible
                        // advance or height, and every out-of-flow box,
                        // remains a real separator.
                        let transparent_anchor = inline_box.kind == InlineBoxKind::InFlow
                            && inline_box.width == 0.0
                            && inline_box.height == 0.0;
                        if !transparent_anchor {
                            if !current_word.is_empty() {
                                visual_words.push(VisualWord {
                                    glyphs: core::mem::take(&mut current_word),
                                    spaces_before: core::mem::take(&mut current_word_spaces_before),
                                    segment,
                                });
                            }
                            current_word_spaces_before.clear();
                            pending_spaces_after.clear();
                            segment += 1;
                        }
                    }
                    LineItem::Run(run) => {
                        for cluster in run.visual_clusters() {
                            let range = cluster.text_range();
                            let advance = cluster.advance();
                            if cluster.is_space_or_nbsp() {
                                if !current_word.is_empty() {
                                    visual_words.push(VisualWord {
                                        glyphs: core::mem::take(&mut current_word),
                                        spaces_before: core::mem::take(
                                            &mut current_word_spaces_before,
                                        ),
                                        segment,
                                    });
                                }
                                if overlaps_protected(protected, &range) {
                                    current_word_spaces_before.clear();
                                    pending_spaces_after.clear();
                                    segment += 1;
                                } else if !overlaps_protected(preformatted, &range)
                                    && let Some(index) = shaped_atom_index(cluster)
                                {
                                    pending_spaces_after.push(index);
                                }
                                inline += advance;
                                continue;
                            }
                            if overlaps_protected(protected, &range) {
                                if !current_word.is_empty() {
                                    visual_words.push(VisualWord {
                                        glyphs: core::mem::take(&mut current_word),
                                        spaces_before: core::mem::take(
                                            &mut current_word_spaces_before,
                                        ),
                                        segment,
                                    });
                                }
                                current_word_spaces_before.clear();
                                pending_spaces_after.clear();
                                segment += 1;
                                inline += advance;
                                continue;
                            }

                            let source_text_node =
                                source_text_node_index(source_text_nodes, &range);
                            let cre_script_locked_spacing =
                                range_has_cre_script_locked_spacing(text, &range, &scripts);
                            let previous_text_node =
                                current_word.last().and_then(|glyph| glyph.source_text_node);
                            if previous_text_node
                                .zip(source_text_node)
                                .is_some_and(|(previous, current)| previous != current)
                            {
                                visual_words.push(VisualWord {
                                    glyphs: core::mem::take(&mut current_word),
                                    spaces_before: core::mem::take(&mut current_word_spaces_before),
                                    segment,
                                });
                            }
                            if current_word.is_empty() {
                                current_word_spaces_before =
                                    core::mem::take(&mut pending_spaces_after);
                            }
                            current_word.push(BoundaryGlyph {
                                cluster,
                                inline,
                                source_text_node,
                                cre_script_locked_spacing,
                                repeated_hyphen: false,
                            });
                            inline += advance;
                        }
                    }
                }
            }
            if let Some(glyph) = duplicate_glyph
                .as_ref()
                .filter(|glyph| glyph.cluster.run().is_rtl())
                .cloned()
            {
                let different_source_node = current_word
                    .last()
                    .and_then(|previous| previous.source_text_node)
                    .zip(glyph.source_text_node)
                    .is_some_and(|(previous, current)| previous != current);
                if different_source_node && !current_word.is_empty() {
                    visual_words.push(VisualWord {
                        glyphs: core::mem::take(&mut current_word),
                        spaces_before: core::mem::take(&mut current_word_spaces_before),
                        segment,
                    });
                }
                if current_word.is_empty() {
                    current_word_spaces_before = core::mem::take(&mut pending_spaces_after);
                }
                current_word.push(glyph);
            }
            if !current_word.is_empty() {
                visual_words.push(VisualWord {
                    glyphs: current_word,
                    spaces_before: current_word_spaces_before,
                    segment,
                });
            }

            // CRE can take ordinary-space shrink from anywhere on this line to
            // make room for a correction, including when the adjacent source
            // text nodes meet without a separator.
            let dialogue_prefix_boundaries = if line_index == 0 {
                cre_dialogue_prefix_boundaries(&visual_words, text, &line.text_range())
            } else {
                alloc::vec![false; visual_words.len().saturating_sub(1)]
            };
            let mut dialogue_locked_spaces = Vec::new();
            for (boundary, locked) in dialogue_prefix_boundaries.iter().copied().enumerate() {
                if locked {
                    dialogue_locked_spaces.extend(
                        visual_words[boundary]
                            .spaces_before
                            .iter()
                            .chain(&visual_words[boundary + 1].spaces_before)
                            .copied(),
                    );
                }
            }
            dialogue_locked_spaces.sort_unstable();
            dialogue_locked_spaces.dedup();
            let mut eligible_spaces: Vec<_> = visual_words
                .iter()
                .flat_map(|word| word.spaces_before.iter().copied())
                .filter(|index| dialogue_locked_spaces.binary_search(index).is_err())
                .collect();
            eligible_spaces.sort_unstable();
            eligible_spaces.dedup();
            let mut boundary_corrections = Vec::new();
            let mut word_masks: Vec<Option<InkMask>> = Vec::with_capacity(visual_words.len());
            word_masks.resize_with(visual_words.len(), || None);
            let mut word_spans: Vec<Option<Option<(f32, f32)>>> =
                alloc::vec![None; visual_words.len()];
            for (word_index, pair) in visual_words.windows(2).enumerate() {
                let (left_word, right_word) = (&pair[0], &pair[1]);
                if left_word.segment != right_word.segment {
                    continue;
                }
                let Some(left_edge) = left_word.glyphs.last() else {
                    continue;
                };
                let Some(right_edge) = right_word.glyphs.first() else {
                    continue;
                };
                // CRE locks spacing for these scripts across the complete
                // visual word, so any such glyph in either word suppresses
                // source-node collision correction at this boundary.
                if !distinct_source_text_nodes(
                    left_edge.source_text_node,
                    right_edge.source_text_node,
                ) || (visual_word_is_preformatted(preformatted, left_word)
                    && visual_word_is_preformatted(preformatted, right_word))
                    || visual_word_has_cre_script_locked_spacing(left_word)
                    || visual_word_has_cre_script_locked_spacing(right_word)
                    || dialogue_prefix_boundaries
                        .get(word_index)
                        .copied()
                        .unwrap_or(false)
                {
                    continue;
                }
                for index in [word_index, word_index + 1] {
                    if word_spans[index].is_none() {
                        word_spans[index] = Some(visual_word_ink_span(
                            &visual_words[index].glyphs,
                            &font_weight_strength,
                        ));
                    }
                }
                // Words whose ink boxes are apart cannot collide: skip drawing
                // their outlines. Most source-node boundaries have a space.
                let apart = match (word_spans[word_index], word_spans[word_index + 1]) {
                    (Some(Some(left)), Some(Some(right))) => spans_apart(left, right),
                    _ => false,
                };
                if apart {
                    #[cfg(debug_assertions)]
                    {
                        let left = visual_word_mask(
                            &line,
                            &left_word.glyphs,
                            &font_weight_strength,
                            hinting_engine.as_ref(),
                        );
                        let right = visual_word_mask(
                            &line,
                            &right_word.glyphs,
                            &font_weight_strength,
                            hinting_engine.as_ref(),
                        );
                        let minimum = (left_edge
                            .cluster
                            .run()
                            .font_size()
                            .max(right_edge.cluster.run().font_size())
                            / 40.0)
                            .floor()
                            .max(1.0);
                        debug_assert!(
                            left.zip(right).is_none_or(|(left, right)| ink_overlap(
                                &left,
                                &right,
                                minimum as i32
                            )
                            .is_none()),
                            "words with apart ink boxes collided"
                        );
                    }
                    continue;
                }
                if word_masks[word_index].is_none() {
                    word_masks[word_index] = visual_word_mask(
                        &line,
                        &left_word.glyphs,
                        &font_weight_strength,
                        hinting_engine.as_ref(),
                    );
                }
                if word_masks[word_index + 1].is_none() {
                    word_masks[word_index + 1] = visual_word_mask(
                        &line,
                        &right_word.glyphs,
                        &font_weight_strength,
                        hinting_engine.as_ref(),
                    );
                }
                let (Some(left), Some(right)) = (
                    word_masks[word_index].as_ref(),
                    word_masks[word_index + 1].as_ref(),
                ) else {
                    continue;
                };
                let minimum = (left_edge
                    .cluster
                    .run()
                    .font_size()
                    .max(right_edge.cluster.run().font_size())
                    / 40.0)
                    .floor()
                    .max(1.0);
                let Some(overlap) = ink_overlap(&left, &right, minimum as i32) else {
                    continue;
                };
                let correction = (overlap + minimum).ceil();
                if correction >= 1.0 {
                    if right_edge.repeated_hyphen {
                        boundary_corrections.push((BoundaryTarget::RepeatedHyphen, correction));
                    } else if let Some(cluster_index) = shaped_atom_index(right_edge.cluster) {
                        boundary_corrections
                            .push((BoundaryTarget::ClusterBefore(cluster_index), correction));
                    }
                }
            }

            if boundary_corrections.is_empty() {
                continue;
            }
            let mut space_budgets = Vec::new();
            for index in eligible_spaces {
                let capacity = self.data.space_shrink.get(index).copied().unwrap_or(0.0);
                let already_spent = self.data.line_shrinks[line.data.line_shrinks.clone()]
                    .iter()
                    .find(|&&(cluster, _)| cluster as usize == index)
                    .map_or(0.0, |&(_, amount)| amount);
                let remaining = (capacity - already_spent).max(0.0);
                if remaining > 0.0 {
                    // CRE's collision correction can take about ten percent
                    // beyond the configured minimum, with a one-pixel floor.
                    let extra = (remaining / 10.0).floor().max(1.0);
                    space_budgets.push((index, remaining, extra));
                }
            }
            let normal_capacity: f32 = space_budgets.iter().map(|(_, normal, _)| *normal).sum();
            let extra_capacity: f32 = space_budgets.iter().map(|(_, _, extra)| *extra).sum();
            // Keep a pre-existing line overflow in the budget. CRE subtracts
            // that deficit from the space available for collision correction;
            // clamping `free` to zero would let an already overfull line grow.
            let correction_capacity = (free + normal_capacity + extra_capacity).max(0.0);
            let mut correction_remaining = correction_capacity;
            let mut corrected = 0.0;
            for (target, requested) in boundary_corrections {
                let applied = requested.min(correction_remaining);
                if applied < 1.0 {
                    break;
                }
                match target {
                    BoundaryTarget::ClusterBefore(index) => spacing.push((index, applied)),
                    BoundaryTarget::RepeatedHyphen => {
                        duplicate_hyphen_corrections[line_index] += applied;
                    }
                }
                corrected += applied;
                correction_remaining -= applied;
            }
            if corrected == 0.0 {
                continue;
            }

            let shrink_needed = (corrected - free).max(0.0);
            let (additions, spent) = allocate_collision_space_shrink(&space_budgets, shrink_needed);
            line_shrink_additions[line_index].extend(additions);
            line_advances[line_index] += corrected - spent;
        }

        if spacing.is_empty()
            && duplicate_hyphen_corrections
                .iter()
                .all(|correction| *correction == 0.0)
        {
            return false;
        }
        for (cluster, advance) in spacing {
            self.data
                .cluster_spacing
                .resize(self.data.cluster_spacing.len().max(cluster + 1), Gaps::ZERO);
            self.data.cluster_spacing[cluster].before += advance;
        }
        let previous_line_shrinks = core::mem::take(&mut self.data.line_shrinks);
        let mut merged_line_shrinks = Vec::with_capacity(
            previous_line_shrinks.len() + line_shrink_additions.iter().map(Vec::len).sum::<usize>(),
        );
        let mut line_shrink_ranges = Vec::with_capacity(self.data.lines.len());
        for (index, line) in self.data.lines.iter().enumerate() {
            let mut entries = previous_line_shrinks[line.line_shrinks.clone()].to_vec();
            entries.extend_from_slice(&line_shrink_additions[index]);
            entries.sort_unstable_by_key(|&(cluster, _)| cluster);
            let mut merged = Vec::with_capacity(entries.len());
            for (cluster, amount) in entries {
                if let Some((last_cluster, last_amount)) = merged.last_mut()
                    && *last_cluster == cluster
                {
                    *last_amount += amount;
                } else {
                    merged.push((cluster, amount));
                }
            }
            let start = merged_line_shrinks.len();
            merged_line_shrinks.extend(merged);
            line_shrink_ranges.push(start..merged_line_shrinks.len());
        }
        self.data.line_shrinks = merged_line_shrinks;
        for (line_index, ((line, advance), shrink_range)) in self
            .data
            .lines
            .iter_mut()
            .zip(line_advances)
            .zip(line_shrink_ranges)
            .enumerate()
        {
            line.metrics.advance += advance;
            line.line_shrinks = shrink_range;
            if let Some(hyphen) = line.leading_duplicate_hyphen.as_mut() {
                hyphen.correction += duplicate_hyphen_corrections[line_index];
            }
        }
        true
    }
}

fn allocate_collision_space_shrink(
    budgets: &[(usize, f32, f32)],
    requested: f32,
) -> (Vec<(u32, f32)>, f32) {
    let mut remaining = requested.max(0.0);
    let mut additions = Vec::new();
    let mut spent = 0.0;
    for &(index, normal, _) in budgets {
        let amount = remaining.min(normal.max(0.0));
        if amount > 0.0 {
            additions.push((index as u32, amount));
            remaining -= amount;
            spent += amount;
        }
        if remaining <= f32::EPSILON {
            return (additions, spent);
        }
    }
    // The final correction allowance is the separate per-space extra budget,
    // not a second use of the configured normal shrink allowance.
    for &(index, _, extra) in budgets {
        let amount = remaining.min(extra.max(0.0));
        if amount > 0.0 {
            additions.push((index as u32, amount));
            remaining -= amount;
            spent += amount;
        }
        if remaining <= f32::EPSILON {
            break;
        }
    }
    (additions, spent)
}

#[derive(Clone, Copy)]
struct BoundaryGlyph<'a, B: Brush> {
    cluster: Cluster<'a, B>,
    inline: f32,
    source_text_node: Option<usize>,
    cre_script_locked_spacing: bool,
    repeated_hyphen: bool,
}

#[derive(Clone, Copy)]
enum BoundaryTarget {
    ClusterBefore(usize),
    RepeatedHyphen,
}

struct VisualWord<'a, B: Brush> {
    glyphs: Vec<BoundaryGlyph<'a, B>>,
    spaces_before: Vec<usize>,
    segment: usize,
}

fn overlaps_protected(protected: &[Range<usize>], range: &Range<usize>) -> bool {
    protected
        .iter()
        .any(|candidate| candidate.start < range.end && range.start < candidate.end)
}

fn fully_in_ranges(ranges: &[Range<usize>], candidate: &Range<usize>) -> bool {
    ranges
        .iter()
        .any(|range| range.start <= candidate.start && candidate.end <= range.end)
}

fn visual_word_is_preformatted<B: Brush>(
    ranges: &[Range<usize>],
    word: &VisualWord<'_, B>,
) -> bool {
    !word.glyphs.is_empty()
        && word
            .glyphs
            .iter()
            .all(|glyph| fully_in_ranges(ranges, &glyph.cluster.text_range()))
}

/// Whether every text run on the line lies inside the same source text node.
/// Run ranges include synthetic text, and each cluster's range lies inside its
/// run's, so no two clusters of such a line belong to different nodes.
fn line_runs_share_one_source_text_node<B: Brush>(
    line: &Line<'_, B>,
    nodes: &[Range<usize>],
) -> bool {
    let mut shared = None;
    for item in line.items_nonpositioned() {
        if let LineItem::Run(run) = item {
            match source_text_node_index(nodes, &run.text_range()) {
                Some(node) if shared.is_none_or(|shared| shared == node) => shared = Some(node),
                _ => return false,
            }
        }
    }
    true
}

fn source_text_node_index(nodes: &[Range<usize>], range: &Range<usize>) -> Option<usize> {
    let index = nodes.partition_point(|node| node.end <= range.start);
    nodes
        .get(index)
        .and_then(|node| (node.start <= range.start && range.end <= node.end).then_some(index))
}

fn repeated_hyphen_boundary_glyph<'a, B: Brush>(
    line: &Line<'a, B>,
    hyphen: super::data::DuplicateHyphen,
    source_text_nodes: &[Range<usize>],
    scripts: &CodePointMapDataBorrowed<'_, Script>,
    text: &str,
) -> Option<BoundaryGlyph<'a, B>> {
    line.items().find_map(|item| {
        let PositionedLayoutItem::GlyphRun(positioned) = item else {
            return None;
        };
        let run = positioned.run();
        if run.shaped_text_run_index as usize != hyphen.run_index
            || run.synthetic_clusters != Some((hyphen.cluster, hyphen.cluster + 1))
            || !run.text_range().is_empty()
        {
            return None;
        }
        let cluster = run.clusters().next()?;
        let source_range = cluster
            .run
            .full_slice()
            .text_byte_range(cluster.grapheme.char_range());
        let source_text_node = source_text_node_index(source_text_nodes, &source_range)?;
        Some(BoundaryGlyph {
            cluster,
            inline: positioned.offset(),
            source_text_node: Some(source_text_node),
            cre_script_locked_spacing: range_has_cre_script_locked_spacing(
                text,
                &source_range,
                scripts,
            ),
            repeated_hyphen: true,
        })
    })
}

fn distinct_source_text_nodes(left: Option<usize>, right: Option<usize>) -> bool {
    matches!((left, right), (Some(left), Some(right)) if left != right)
}

fn is_cre_locked_spacing_script(script: Script) -> bool {
    matches!(
        script,
        Script::Arabic
            | Script::Nko
            | Script::PsalterPahlavi
            | Script::Mandaic
            | Script::Mongolian
            | Script::PhagsPa
            | Script::Devanagari
            | Script::Bengali
            | Script::Gurmukhi
            | Script::Modi
            | Script::Sharada
            | Script::SylotiNagri
            | Script::Tirhuta
            | Script::Ogham
    )
}

fn range_has_cre_script_locked_spacing(
    text: &str,
    range: &Range<usize>,
    scripts: &CodePointMapDataBorrowed<'_, Script>,
) -> bool {
    text.get(range.clone()).is_some_and(|text| {
        text.chars()
            .any(|ch| is_cre_locked_spacing_script(scripts.get(ch)))
    })
}

fn visual_word_has_cre_script_locked_spacing<B: Brush>(word: &VisualWord<'_, B>) -> bool {
    word.glyphs
        .iter()
        .any(|glyph| glyph.cre_script_locked_spacing)
}

fn cre_dialogue_prefix_boundaries<B: Brush>(
    words: &[VisualWord<'_, B>],
    text: &str,
    paragraph_range: &Range<usize>,
) -> Vec<bool> {
    words
        .windows(2)
        .map(|pair| {
            let (left, right) = (&pair[0], &pair[1]);
            left.segment == right.segment
                && visual_word_source_range(left)
                    .zip(visual_word_source_range(right))
                    .is_some_and(|(left, right)| {
                        cre_dialogue_prefix_source_boundary(text, paragraph_range, &left, &right)
                    })
        })
        .collect()
}

fn visual_word_source_range<B: Brush>(word: &VisualWord<'_, B>) -> Option<Range<usize>> {
    let mut glyphs = word.glyphs.iter();
    let first = glyphs.next()?.cluster.text_range();
    let (start, end) = glyphs.fold((first.start, first.end), |(start, end), glyph| {
        let range = glyph.cluster.text_range();
        (start.min(range.start), end.max(range.end))
    });
    Some(start..end)
}

fn cre_dialogue_prefix_source_boundary(
    text: &str,
    paragraph_range: &Range<usize>,
    left: &Range<usize>,
    right: &Range<usize>,
) -> bool {
    let (marker, following) = if left.end <= right.start {
        (left, right)
    } else if right.end <= left.start {
        (right, left)
    } else {
        return false;
    };
    let Some(separator) = text.get(marker.end..following.start) else {
        return false;
    };
    if separator.is_empty() || !separator.chars().all(|ch| matches!(ch, ' ' | '\u{a0}')) {
        return false;
    }
    let Some(paragraph) = text.get(paragraph_range.clone()) else {
        return false;
    };
    let locked_end = paragraph_range.start + locked_prefix(paragraph);
    if following.start > locked_end || marker.end > locked_end {
        return false;
    }
    let Some(prefix) = text.get(paragraph_range.start..marker.end) else {
        return false;
    };
    let mut markers = prefix.chars().filter(|ch| !matches!(ch, ' ' | '\u{a0}'));
    markers
        .next()
        .is_some_and(|first| opening_mark(first) && markers.all(opening_mark))
}

fn is_cre_dialogue_marker(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(opening_mark) && chars.all(opening_mark)
}

fn visual_word_mask<B: Brush>(
    line: &Line<'_, B>,
    glyphs: &[BoundaryGlyph<'_, B>],
    font_weight_strength: &impl Fn(&crate::FontData, f32, f32) -> f32,
    hinting_engine: Option<&Engine>,
) -> Option<InkMask> {
    let mut masks = Vec::with_capacity(glyphs.len());
    let mut hinting_cache = Vec::<HintingCacheEntry>::new();
    for glyph in glyphs {
        let run = glyph.cluster.run();
        let strength =
            font_weight_strength(run.font(), run.font_attrs().weight.value(), run.font_size());
        let coords: SmallVec<[NormalizedCoord; 8]> = run
            .normalized_coords()
            .iter()
            .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
            .collect();
        let hinting = hinting_engine.and_then(|engine| {
            let font = run.font();
            let font_id = font.data.id();
            let font_index = font.index;
            let font_size = run.font_size().to_bits();
            let variation_bits: Vec<_> = coords.iter().map(|coord| coord.to_bits()).collect();
            let cache_index = hinting_cache
                .iter()
                .position(|cached| {
                    cached.font_id == font_id
                        && cached.font_index == font_index
                        && cached.font_size == font_size
                        && cached.variations == variation_bits
                })
                .unwrap_or_else(|| {
                    let instance =
                        collision_hinting_instance(font, run.font_size(), &coords, engine);
                    hinting_cache.push(HintingCacheEntry {
                        font_id,
                        font_index,
                        font_size,
                        variations: variation_bits,
                        instance,
                    });
                    hinting_cache.len() - 1
                });
            hinting_cache[cache_index].instance.as_ref()
        });
        if let Some(mask) = collision_mask(
            glyph.cluster,
            glyph.inline,
            line.style_baseline(glyph.cluster.style_index()),
            strength,
            glyph.cluster.glyph_x_scale(),
            hinting,
        ) {
            masks.push(mask);
        }
    }
    merge_ink_masks(&masks)
}

/// The horizontal extent, in pixels, that a visual word's collision mask can
/// hold ink in, from glyph metrics alone (no outlines are drawn).
///
/// [`collision_mask`] rasterizes each cluster into a box running from
/// `floor(min_x) - 1` to `ceil(max_x) + 1` of the same metric bounds, and ink
/// outside the box is clipped, so this bound is exact for that path. Returns
/// `None` when a cluster needs synthetic emboldening: that path sizes its box
/// from the expanded outline instead, so the word gets the full check.
/// A word with no measurable glyph gives an empty span (`min > max`).
fn visual_word_ink_span<B: Brush>(
    glyphs: &[BoundaryGlyph<'_, B>],
    font_weight_strength: &impl Fn(&crate::FontData, f32, f32) -> f32,
) -> Option<(f32, f32)> {
    let (mut word_min, mut word_max) = (f32::INFINITY, f32::NEG_INFINITY);
    for glyph in glyphs {
        let run = glyph.cluster.run();
        let strength =
            font_weight_strength(run.font(), run.font_attrs().weight.value(), run.font_size());
        if !strength.is_finite() || strength.abs() > 32.0 {
            // `collision_mask` draws nothing for this cluster.
            continue;
        }
        if strength != 0.0 {
            return None;
        }
        let glyph_x_scale = glyph.cluster.glyph_x_scale();
        if !glyph_x_scale.is_finite() {
            continue;
        }
        let glyph_x_scale = glyph_x_scale.clamp(0.05, 1.0);
        let skew = run.synthesis().skew().unwrap_or(0.0).to_radians().tan();
        let font = run.font();
        let Ok(face) = FontRef::from_index(font.data.as_ref(), font.index) else {
            continue;
        };
        let coords: SmallVec<[NormalizedCoord; 8]> = run
            .normalized_coords()
            .iter()
            .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
            .collect();
        let metrics = face.glyph_metrics(Size::new(run.font_size()), LocationRef::new(&coords));
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        for shaped in glyph.cluster.glyphs() {
            let Some(bounds) = metrics.bounds(GlyphId::new(shaped.id)) else {
                continue;
            };
            let glyph_inline = snap_glyph_x(glyph.inline + shaped.x);
            for y in [bounds.y_min, bounds.y_max] {
                for x in [bounds.x_min, bounds.x_max] {
                    let x = glyph_inline + (x + y * skew) * glyph_x_scale;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        if min_x.is_finite() && max_x.is_finite() {
            word_min = word_min.min(min_x);
            word_max = word_max.max(max_x);
        } else if min_x.is_finite() || max_x.is_finite() || min_x.is_nan() || max_x.is_nan() {
            // A non-finite edge from real bounds: do not guess.
            return None;
        }
    }
    Some((word_min, word_max))
}

/// Whether two word ink spans from [`visual_word_ink_span`] cannot produce a
/// positive [`ink_overlap`]. The left word's ink pixels lie at or before
/// `ceil(max)`, and the right word's at or after `floor(min) - 1`; an overlap
/// needs a left ink pixel at or after a right one.
fn spans_apart(left: (f32, f32), right: (f32, f32)) -> bool {
    if left.0 > left.1 || right.0 > right.1 {
        return true;
    }
    left.1.ceil() < right.0.floor() - 1.0
}

fn shaped_atom_index<B: Brush>(cluster: Cluster<'_, B>) -> Option<usize> {
    let byte = u32::try_from(cluster.text_range().start).ok()?;
    let atom = cluster.run().line_slice().atom_at_text_byte(byte)?;
    Some(atom.shaped_clusters_range().start as usize)
}

#[derive(Default)]
struct InkMask {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

struct HintingCacheEntry {
    font_id: u64,
    font_index: u32,
    font_size: u32,
    variations: Vec<i16>,
    instance: Option<HintingInstance>,
}

fn collision_hinting_instance(
    font: &crate::FontData,
    size: f32,
    variations: &[NormalizedCoord],
    engine: &Engine,
) -> Option<HintingInstance> {
    let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let options = HintingOptions {
        engine: engine.clone(),
        target: Target::Smooth {
            mode: SmoothMode::Light,
            symmetric_rendering: false,
            preserve_linear_metrics: true,
        },
    };
    HintingInstance::new(&face.outline_glyphs(), Size::new(size), variations, options).ok()
}

fn collision_mask<B: Brush>(
    cluster: Cluster<'_, B>,
    inline: f32,
    baseline: f32,
    font_weight_strength: f32,
    glyph_x_scale: f32,
    hinting: Option<&HintingInstance>,
) -> Option<InkMask> {
    let run = cluster.run();
    let synthesis = run.synthesis();
    if !font_weight_strength.is_finite() || font_weight_strength.abs() > 32.0 {
        return None;
    }
    if !glyph_x_scale.is_finite() {
        return None;
    }
    let glyph_x_scale = glyph_x_scale.clamp(0.05, 1.0);
    let skew = synthesis.skew().unwrap_or(0.0).to_radians().tan();
    let font = run.font();
    let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let coords: SmallVec<[NormalizedCoord; 8]> = run
        .normalized_coords()
        .iter()
        .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
        .collect();
    let metrics = face.glyph_metrics(Size::new(run.font_size()), LocationRef::new(&coords));
    let glyphs: Vec<Glyph> = cluster.glyphs().collect();
    if glyphs.is_empty() {
        return None;
    }

    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut visible = Vec::new();
    for glyph in glyphs {
        let Some(bounds) = metrics.bounds(GlyphId::new(glyph.id)) else {
            continue;
        };
        let glyph_inline = snap_glyph_x(inline + glyph.x);
        let glyph_baseline = snap_glyph_y(baseline + glyph.y);
        let xs = [bounds.x_min, bounds.x_max];
        let ys = [bounds.y_min, bounds.y_max];
        let (mut glyph_min_x, mut glyph_max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        for y in ys {
            for x in xs {
                let x = glyph_inline + (x + y * skew) * glyph_x_scale;
                let y = glyph_baseline - y;
                glyph_min_x = glyph_min_x.min(x);
                glyph_max_x = glyph_max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        min_x = min_x.min(glyph_min_x);
        max_x = max_x.max(glyph_max_x);
        visible.push((glyph, glyph_inline, glyph_baseline));
    }
    if visible.is_empty() || ![min_x, min_y, max_x, max_y].iter().all(|v| v.is_finite()) {
        return None;
    }
    if font_weight_strength != 0.0 {
        return synthetic_collision_mask(
            &face,
            &visible,
            run.font_size(),
            &coords,
            hinting,
            glyph_x_scale,
            skew,
            font_weight_strength,
        );
    }
    // Hinted points can extend slightly beyond unhinted glyph metrics. The
    // extra transparent rim includes those shifts without inventing ink.
    let left = min_x.floor() - 1.0;
    let top = min_y.floor() - 1.0;
    let width = (max_x.ceil() + 1.0 - left) as usize;
    let height = (max_y.ceil() + 1.0 - top) as usize;
    if width == 0 || height == 0 || width > 512 || height > 512 || width * height > 64 * 1024 {
        return None;
    }

    let outlines = face.outline_glyphs();
    let mut drawn = 0usize;
    let mut alpha = alloc::vec![0; width * height];
    for (glyph, glyph_inline, glyph_baseline) in visible {
        let Some(outline) = outlines.get(GlyphId::new(glyph.id)) else {
            continue;
        };
        let mut pen = CollisionPathPen::default();
        let draw_result = if let Some(hinting) = hinting {
            outline.draw(DrawSettings::hinted(hinting, false), &mut pen)
        } else {
            outline.draw(
                DrawSettings::unhinted(Size::new(run.font_size()), coords.as_slice()),
                &mut pen,
            )
        };
        if draw_result.is_err() {
            if hinting.is_none() {
                continue;
            }
            pen = CollisionPathPen::default();
            if outline
                .draw(
                    DrawSettings::unhinted(Size::new(run.font_size()), coords.as_slice()),
                    &mut pen,
                )
                .is_err()
            {
                continue;
            }
        }
        if pen.overflowed || pen.elements.is_empty() {
            continue;
        }
        let Some(path) = map_collision_path(&BezPath::from_vec(pen.elements), |point| {
            let x = f64::from(glyph_inline)
                + (point.x + point.y * f64::from(skew)) * f64::from(glyph_x_scale);
            let y = f64::from(glyph_baseline) - point.y;
            finite_collision_point(x, y)
        }) else {
            continue;
        };
        let Some(glyph_alpha) = rasterize_collision_path(
            path.elements(),
            f64::from(left),
            f64::from(top),
            width,
            height,
        ) else {
            continue;
        };
        for (pixel, ink) in alpha.iter_mut().zip(glyph_alpha) {
            *pixel = (*pixel).max(ink);
        }
        drawn += 1;
    }
    if drawn == 0 {
        return None;
    }
    Some(InkMask {
        left: left as i32,
        top: top as i32,
        width,
        height,
        alpha,
    })
}

fn snap_glyph_x(position: f32) -> f32 {
    (position * 4.0).round() / 4.0
}

fn snap_glyph_y(position: f32) -> f32 {
    position.round()
}

fn synthetic_collision_mask(
    face: &FontRef<'_>,
    glyphs: &[(Glyph, f32, f32)],
    size: f32,
    coords: &[NormalizedCoord],
    hinting: Option<&HintingInstance>,
    glyph_x_scale: f32,
    skew: f32,
    strength: f32,
) -> Option<InkMask> {
    let outlines = face.outline_glyphs();
    let mut masks = Vec::with_capacity(glyphs.len());
    for (glyph, inline, baseline) in glyphs {
        let Some(outline) = outlines.get(GlyphId::new(glyph.id)) else {
            continue;
        };
        let mut pen = CollisionPathPen::default();
        let draw_result = if let Some(hinting) = hinting {
            outline.draw(DrawSettings::hinted(hinting, false), &mut pen)
        } else {
            outline.draw(DrawSettings::unhinted(Size::new(size), coords), &mut pen)
        };
        if draw_result.is_err() {
            if hinting.is_none() {
                continue;
            }
            pen = CollisionPathPen::default();
            if outline
                .draw(DrawSettings::unhinted(Size::new(size), coords), &mut pen)
                .is_err()
            {
                continue;
            }
        }
        if pen.overflowed || pen.elements.is_empty() {
            continue;
        }
        let path = BezPath::from_vec(pen.elements);
        let (path, border) = expand_collision_path(path, strength)?;
        let transform = |point: CurvePoint| {
            let x = f64::from(*inline)
                + (point.x + point.y * f64::from(skew)) * f64::from(glyph_x_scale);
            let y = f64::from(*baseline) - point.y;
            finite_collision_point(x, y)
        };
        let path = map_collision_path(&path, transform)?;
        let border = map_collision_path(&border, transform)?;
        let bounds = path.bounding_box().union(border.bounding_box());
        let left = bounds.x0.floor();
        let top = bounds.y0.floor();
        let raw_width = bounds.x1.ceil() - left;
        let raw_height = bounds.y1.ceil() - top;
        if ![left, top, raw_width, raw_height]
            .iter()
            .all(|value| value.is_finite())
            || raw_width < 1.0
            || raw_height < 1.0
            || raw_width > 512.0
            || raw_height > 512.0
            || raw_width * raw_height > 64.0 * 1024.0
        {
            return None;
        }
        let width = raw_width as usize;
        let height = raw_height as usize;
        let mut alpha = rasterize_collision_path(path.elements(), left, top, width, height)?;
        let boundary = rasterize_collision_path(border.elements(), left, top, width, height)?;
        for (pixel, edge) in alpha.iter_mut().zip(boundary) {
            let paper = 255 - u16::from(edge);
            let current = u16::from(*pixel);
            *pixel = if strength > 0.0 {
                (255 - (((255 - current) * paper + 127) / 255)) as u8
            } else {
                ((current * paper + 127) / 255) as u8
            };
        }
        masks.push(InkMask {
            left: left as i32,
            top: top as i32,
            width,
            height,
            alpha,
        });
    }
    merge_ink_masks(&masks)
}

fn expand_collision_path(path: BezPath, strength: f32) -> Option<(BezPath, BezPath)> {
    let bounds = path.bounding_box();
    if !strength.is_finite()
        || strength.abs() > 32.0
        || ![
            bounds.x0,
            bounds.y0,
            bounds.x1,
            bounds.y1,
            bounds.width(),
            bounds.height(),
        ]
        .iter()
        .all(|value| value.is_finite())
        || bounds.width() > 4096.0
        || bounds.height() > 4096.0
    {
        return None;
    }
    // Match the glyph painter: expand along the font's horizontal bearing axis
    // before applying the italic shear, then combine or subtract the outline.
    let offset = f64::from(strength) / 2.0;
    let path = map_collision_path(&path, |point| {
        finite_collision_point(point.x + offset, point.y)
    })?;
    let border = kurbo::stroke(
        path.elements().iter().copied(),
        &Stroke::new(f64::from(strength.abs())).with_join(Join::Miter),
        &StrokeOpts::default(),
        0.05,
    );
    (border.elements().len() <= 65_536).then_some((path, border))
}

fn map_collision_path(
    path: &BezPath,
    mut map: impl FnMut(CurvePoint) -> Option<CurvePoint>,
) -> Option<BezPath> {
    let mut elements = Vec::with_capacity(path.elements().len());
    for element in path.elements() {
        elements.push(match *element {
            PathEl::MoveTo(point) => PathEl::MoveTo(map(point)?),
            PathEl::LineTo(point) => PathEl::LineTo(map(point)?),
            PathEl::QuadTo(control, point) => PathEl::QuadTo(map(control)?, map(point)?),
            PathEl::CurveTo(control0, control1, point) => {
                PathEl::CurveTo(map(control0)?, map(control1)?, map(point)?)
            }
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    Some(BezPath::from_vec(elements))
}

fn finite_collision_point(x: f64, y: f64) -> Option<CurvePoint> {
    (x.is_finite() && y.is_finite() && x.abs() <= 4096.0 && y.abs() <= 4096.0)
        .then_some(CurvePoint::new(x, y))
}

fn rasterize_collision_path(
    path: &[PathEl],
    left: f64,
    top: f64,
    width: usize,
    height: usize,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > 512 || height > 512 || width * height > 64 * 1024 {
        return None;
    }
    let local = |curve_point: CurvePoint| {
        let x = (curve_point.x - left) as f32;
        let y = (curve_point.y - top) as f32;
        (x.is_finite() && y.is_finite()).then_some(point(x, y))
    };
    let mut rasterizer = Rasterizer::new(width, height);
    let mut first = point(0.0, 0.0);
    let mut previous = first;
    for segment in path {
        match *segment {
            PathEl::MoveTo(at) => {
                first = local(at)?;
                previous = first;
            }
            PathEl::LineTo(at) => {
                let next = local(at)?;
                rasterizer.draw_line(previous, next);
                previous = next;
            }
            PathEl::QuadTo(control, at) => {
                let next = local(at)?;
                rasterizer.draw_quad(previous, local(control)?, next);
                previous = next;
            }
            PathEl::CurveTo(control0, control1, at) => {
                let next = local(at)?;
                rasterizer.draw_cubic(previous, local(control0)?, local(control1)?, next);
                previous = next;
            }
            PathEl::ClosePath => {
                rasterizer.draw_line(previous, first);
                previous = first;
            }
        }
    }
    let mut alpha = alloc::vec![0; width * height];
    rasterizer.for_each_pixel(|index, coverage| {
        alpha[index] = (coverage.min(1.0) * 255.0 + 0.5) as u8;
    });
    Some(alpha)
}

#[derive(Default)]
struct CollisionPathPen {
    elements: Vec<PathEl>,
    overflowed: bool,
}

impl CollisionPathPen {
    const MAX_ELEMENTS: usize = 8192;

    fn push(&mut self, element: PathEl) {
        if self.elements.len() == Self::MAX_ELEMENTS {
            self.overflowed = true;
        } else if !self.overflowed {
            self.elements.push(element);
        }
    }
}

impl OutlinePen for CollisionPathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push(PathEl::MoveTo(CurvePoint::new(f64::from(x), f64::from(y))));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.push(PathEl::LineTo(CurvePoint::new(f64::from(x), f64::from(y))));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.push(PathEl::QuadTo(
            CurvePoint::new(f64::from(cx), f64::from(cy)),
            CurvePoint::new(f64::from(x), f64::from(y)),
        ));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.push(PathEl::CurveTo(
            CurvePoint::new(f64::from(cx0), f64::from(cy0)),
            CurvePoint::new(f64::from(cx1), f64::from(cy1)),
            CurvePoint::new(f64::from(x), f64::from(y)),
        ));
    }

    fn close(&mut self) {
        self.push(PathEl::ClosePath);
    }
}

fn merge_ink_masks(masks: &[InkMask]) -> Option<InkMask> {
    masks.first()?;
    let left = masks.iter().map(|mask| mask.left).min()?;
    let top = masks.iter().map(|mask| mask.top).min()?;
    let right = masks
        .iter()
        .map(|mask| mask.left.saturating_add(mask.width as i32))
        .max()?;
    let bottom = masks
        .iter()
        .map(|mask| mask.top.saturating_add(mask.height as i32))
        .max()?;
    let width = usize::try_from(right.saturating_sub(left)).ok()?;
    let height = usize::try_from(bottom.saturating_sub(top)).ok()?;
    if width == 0 || height == 0 || width > 4096 || height > 512 || width * height > 64 * 1024 {
        return None;
    }
    let mut alpha = alloc::vec![0; width * height];
    for mask in masks {
        for y in 0..mask.height {
            let destination_y =
                (mask.top + y as i32 - top) as usize * width + (mask.left - left) as usize;
            let source_y = y * mask.width;
            for x in 0..mask.width {
                let destination = destination_y + x;
                alpha[destination] = alpha[destination].max(mask.alpha[source_y + x]);
            }
        }
    }
    Some(InkMask {
        left,
        top,
        width,
        height,
        alpha,
    })
}

fn ink_overlap(left: &InkMask, right: &InkMask, vertical_spread: i32) -> Option<f32> {
    let spread = vertical_spread.max(0);
    let left_bottom = left.top.saturating_add(left.height as i32);
    let right_bottom = right.top.saturating_add(right.height as i32);
    let top = left.top.max(right.top).saturating_sub(spread);
    let bottom = left_bottom.min(right_bottom).saturating_add(spread);
    let mut overlap = 0i32;
    for y in top..bottom {
        let first_row = y.saturating_sub(spread);
        let last_row = y.saturating_add(spread);
        let left_ink = extreme_ink_x(left, first_row, last_row, true);
        let right_ink = extreme_ink_x(right, first_row, last_row, false);
        if let (Some(left), Some(right)) = (left_ink, right_ink) {
            overlap = overlap.max(left.saturating_sub(right).saturating_add(1));
        }
    }
    (overlap > 0).then_some(overlap as f32)
}

fn extreme_ink_x(mask: &InkMask, first_y: i32, last_y: i32, rightmost: bool) -> Option<i32> {
    let mask_last_y = mask
        .top
        .saturating_add(mask.height as i32)
        .saturating_sub(1);
    let first_y = first_y.max(mask.top);
    let last_y = last_y.min(mask_last_y);
    if first_y > last_y {
        return None;
    }
    let mut extreme: Option<i32> = None;
    for y in first_y..=last_y {
        let row = (y - mask.top) as usize * mask.width;
        let x = if rightmost {
            (0..mask.width).rev().find(|&x| mask.alpha[row + x] >= 0x40)
        } else {
            (0..mask.width).find(|&x| mask.alpha[row + x] >= 0x40)
        };
        let Some(x) = x else {
            continue;
        };
        let x = mask.left + x as i32;
        extreme = Some(match (extreme, rightmost) {
            (Some(current), true) => current.max(x),
            (Some(current), false) => current.min(x),
            (None, _) => x,
        });
    }
    extreme
}

impl<B: Brush> Layout<B> {
    /// Mark shaped clusters that contain a CRE-classified CJK source
    /// character. `characters` contains sorted UTF-8 byte ranges in `text`.
    /// The ranges may cover a base character inside a larger shaped grapheme.
    pub fn set_cluster_cjk_characters(&mut self, text: &str, characters: &[Range<usize>]) -> bool {
        if characters.is_empty()
            || characters
                .iter()
                .any(|range| range.is_empty() || text.get(range.clone()).is_none())
            || characters
                .windows(2)
                .any(|pair| pair[0].end > pair[1].start)
        {
            return false;
        }
        let mut clusters = Vec::new();
        for (index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(index as u32);
            for atom in slice.atoms_start() {
                let bytes = slice.text_byte_range(atom.char_range());
                if text.get(bytes.clone()).is_none() {
                    continue;
                }
                let candidate = characters.partition_point(|range| range.end <= bytes.start);
                let contains_cjk = characters
                    .get(candidate..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|range| range.start < bytes.end)
                    .any(|range| bytes.start <= range.start && range.end <= bytes.end);
                if contains_cjk {
                    clusters.push(atom.shaped_clusters_range().start as usize);
                }
            }
        }
        if clusters.is_empty() {
            return false;
        }
        for cluster in clusters {
            self.data
                .cluster_cjk
                .resize(self.data.cluster_cjk.len().max(cluster + 1), false);
            self.data.cluster_cjk[cluster] = true;
        }
        true
    }

    /// Allow selected shaped atoms to surrender a bounded part of their advance
    /// when the completed line would otherwise overflow. `candidates` are source
    /// byte ranges; a range may be a single character inside a larger shaped
    /// atom. Protected ranges never receive a reduction budget.
    pub fn set_cluster_shrink_percent(
        &mut self,
        text: &str,
        candidates: &[Range<usize>],
        protected: &[Range<usize>],
        minimum_percent: u8,
    ) -> bool {
        self.set_cluster_shrink_percent_with_priorities(
            text,
            candidates,
            protected,
            minimum_percent,
            &[],
        )
    }

    /// Like [`Self::set_cluster_shrink_percent`], but spend line-fit shrink
    /// budgets in ascending priority order. `priorities` contains sorted source
    /// ranges and their priority; unspecified candidates use priority zero.
    pub fn set_cluster_shrink_percent_with_priorities(
        &mut self,
        text: &str,
        candidates: &[Range<usize>],
        protected: &[Range<usize>],
        minimum_percent: u8,
        priorities: &[(Range<usize>, u8)],
    ) -> bool {
        let limits: Vec<_> = candidates
            .iter()
            .map(|range| {
                let priority_at =
                    priorities.partition_point(|(prioritized, _)| prioritized.end <= range.start);
                let priority = priorities
                    .get(priority_at..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|(prioritized, _)| prioritized.start < range.end)
                    .find(|(prioritized, _)| prioritized == range)
                    .map_or(0, |(_, priority)| *priority);
                (range.clone(), minimum_percent, priority)
            })
            .collect();
        self.set_cluster_shrink_percent_with_limits(text, &limits, protected)
    }

    /// Like [`Self::set_cluster_shrink_percent_with_priorities`], but gives
    /// each source range its own minimum width percentage and shrink priority.
    /// This supports line-fit rules whose punctuation widths depend on the
    /// adjacent character. `limits` must be sorted by source range and each
    /// minimum must be between 25 and 99 percent.
    pub fn set_cluster_shrink_percent_with_limits(
        &mut self,
        text: &str,
        limits: &[(Range<usize>, u8, u8)],
        protected: &[Range<usize>],
    ) -> bool {
        if limits.is_empty()
            || limits
                .iter()
                .any(|(_, minimum_percent, _)| !(25..100).contains(minimum_percent))
        {
            return false;
        }
        let edge_limits: Vec<_> = limits
            .iter()
            .map(|(range, minimum, priority)| {
                (range.clone(), *minimum, *priority, false, None, None)
            })
            .collect();
        self.set_cluster_shrink_percent_with_modes(text, &edge_limits, protected, false)
    }

    /// Like [`Self::set_cluster_shrink_percent_with_limits`], but allows a
    /// distinct minimum and priority when a candidate is at a line edge. The
    /// tuple contains the paragraph-context limit, followed by optional
    /// `(minimum_percent, priority)` overrides for line start and line end.
    /// A 100% edge minimum intentionally provides no reduction and suppresses
    /// the paragraph-context limit at that edge.
    pub fn set_cluster_shrink_percent_with_edge_limits(
        &mut self,
        text: &str,
        limits: &[(Range<usize>, u8, u8, Option<(u8, u8)>, Option<(u8, u8)>)],
        protected: &[Range<usize>],
    ) -> bool {
        let limits: Vec<_> = limits
            .iter()
            .map(|(range, minimum, priority, line_start, line_end)| {
                (
                    range.clone(),
                    *minimum,
                    *priority,
                    false,
                    (*line_start).map(|(minimum, priority)| (minimum, priority, false)),
                    (*line_end).map(|(minimum, priority)| (minimum, priority, false)),
                )
            })
            .collect();
        self.set_cluster_shrink_percent_with_modes(text, &limits, protected, false)
    }

    /// Like [`Self::set_cluster_shrink_percent_with_edge_limits`], but each
    /// context may apply the reduction immediately or keep it as a line-fit
    /// budget. Immediate reductions and optional reductions both narrow the
    /// CJK glyph outline when the line is painted.
    ///
    /// The tuple contains the paragraph minimum, priority and immediate flag,
    /// followed by optional line-start and line-end `(minimum, priority,
    /// immediate)` overrides. A 100% minimum suppresses reduction in that
    /// context.
    pub fn set_cluster_shrink_percent_with_adjustment_modes(
        &mut self,
        text: &str,
        limits: &[(
            Range<usize>,
            u8,
            u8,
            bool,
            Option<(u8, u8, bool)>,
            Option<(u8, u8, bool)>,
        )],
        protected: &[Range<usize>],
    ) -> bool {
        self.set_cluster_shrink_percent_with_modes(text, limits, protected, true)
    }

    fn set_cluster_shrink_percent_with_modes(
        &mut self,
        text: &str,
        limits: &[(
            Range<usize>,
            u8,
            u8,
            bool,
            Option<(u8, u8, bool)>,
            Option<(u8, u8, bool)>,
        )],
        protected: &[Range<usize>],
        scale_glyphs: bool,
    ) -> bool {
        if limits.is_empty()
            || limits
                .iter()
                .any(|(_, minimum_percent, _, _, line_start, line_end)| {
                    !(25..=100).contains(minimum_percent)
                        || [line_start, line_end]
                            .into_iter()
                            .flatten()
                            .any(|(minimum, _, _)| !(25..=100).contains(minimum))
                })
        {
            return false;
        }
        let mut additions = Vec::new();
        for (index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(index as u32);
            for atom in slice.atoms_start() {
                let bytes = slice.text_byte_range(atom.char_range());
                if text.get(bytes.clone()).is_none() {
                    continue;
                }
                let candidate =
                    limits.partition_point(|(range, _, _, _, _, _)| range.end <= bytes.start);
                let selected = limits
                    .get(candidate..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|(range, _, _, _, _, _)| range.start < bytes.end)
                    .find(|(range, _, _, _, _, _)| {
                        bytes.start <= range.start && range.end <= bytes.end
                    });
                let Some(selected) = selected else {
                    continue;
                };
                if contains_range(protected, &bytes) || atom.advance() <= 0.0 {
                    continue;
                }
                let cluster = atom.shaped_clusters_range().start as usize;
                // CREngine's fit widths are integer pixels. Keep the same
                // whole-pixel target while retaining fractional paint geometry.
                let natural = atom.advance().round();
                let reduction = |minimum_percent: u8| {
                    if scale_glyphs {
                        natural - (natural * f32::from(minimum_percent) / 100.0).floor()
                    } else {
                        (natural * f32::from(100 - minimum_percent) / 100.0).floor()
                    }
                };
                let mode = |minimum_percent: u8, priority: u8, immediate: bool| {
                    let amount = reduction(minimum_percent).max(0.0);
                    if immediate {
                        (0.0, priority, amount)
                    } else {
                        (amount, priority, 0.0)
                    }
                };
                let paragraph = mode(selected.1, selected.2, selected.3);
                let line_start = selected
                    .4
                    .map(|(minimum, priority, immediate)| mode(minimum, priority, immediate));
                let line_end = selected
                    .5
                    .map(|(minimum, priority, immediate)| mode(minimum, priority, immediate));
                if paragraph.0 > 0.0
                    || paragraph.2 > 0.0
                    || line_start
                        .is_some_and(|(capacity, _, forced)| capacity > 0.0 || forced > 0.0)
                    || line_end.is_some_and(|(capacity, _, forced)| capacity > 0.0 || forced > 0.0)
                    || line_start.is_some()
                    || line_end.is_some()
                {
                    additions.push((
                        cluster,
                        paragraph.0,
                        paragraph.1,
                        paragraph.2,
                        line_start,
                        line_end,
                    ));
                }
            }
        }
        let mut applied = false;
        for (cluster, capacity, priority, forced, line_start, line_end) in additions {
            self.data
                .space_shrink
                .resize(self.data.space_shrink.len().max(cluster + 1), 0.0);
            self.data.space_shrink[cluster] += capacity;
            self.data
                .space_shrink_priority
                .resize(self.data.space_shrink_priority.len().max(cluster + 1), 0);
            self.data.space_shrink_priority[cluster] = priority;
            self.data
                .space_shrink_forced
                .resize(self.data.space_shrink_forced.len().max(cluster + 1), 0.0);
            self.data.space_shrink_forced[cluster] += forced;
            self.data.space_shrink_scales_glyph.resize(
                self.data.space_shrink_scales_glyph.len().max(cluster + 1),
                false,
            );
            self.data.space_shrink_scales_glyph[cluster] = scale_glyphs;
            if let Some(line_start) = line_start {
                self.data.space_shrink_line_start.resize(
                    self.data.space_shrink_line_start.len().max(cluster + 1),
                    None,
                );
                self.data.space_shrink_line_start[cluster] = Some(line_start);
            }
            if let Some(line_end) = line_end {
                self.data
                    .space_shrink_line_end
                    .resize(self.data.space_shrink_line_end.len().max(cluster + 1), None);
                self.data.space_shrink_line_end[cluster] = Some(line_end);
            }
            applied = true;
        }
        applied
    }

    /// Scale ordinary spaces and NBSPs after font selection, then permit bounded
    /// shrinking during line fitting. `preserved` contains source ranges whose
    /// spaces retain their current width instead of being scaled. Call before
    /// line breaking. Return whether a space was changed or given shrink capacity.
    /// This is separate from CSS's additive WordSpacing property.
    pub fn set_word_spacing_percent(
        &mut self,
        text: &str,
        scaling: u16,
        minimum: u8,
        preserved: &[Range<usize>],
    ) -> bool {
        self.set_word_spacing_percent_with_condensible_wraps(
            text,
            scaling,
            minimum,
            preserved,
            &[],
            &[],
        )
    }

    /// Like [`Self::set_word_spacing_percent`], but allow selected natural-width
    /// soft-wrap spaces to condense during a contour fit. `condensible_wraps`
    /// names soft-wrapped text ranges whose painted width stays natural, but may
    /// shrink using a budget derived from the scaled width; `protected` ranges
    /// such as preformatted runs never receive this additional capacity.
    pub fn set_word_spacing_percent_with_condensible_wraps(
        &mut self,
        text: &str,
        scaling: u16,
        minimum: u8,
        preserved: &[Range<usize>],
        condensible_wraps: &[Range<usize>],
        protected: &[Range<usize>],
    ) -> bool {
        if !(10..=500).contains(&scaling)
            || !(25..=100).contains(&minimum)
            || (scaling == 100 && minimum == 100)
        {
            return false;
        }
        let mut locked = Vec::new();
        let mut offset = 0;
        for paragraph in text.split_inclusive('\n') {
            let length = locked_prefix(paragraph);
            if length > 0 {
                locked.push(offset..offset + length);
            }
            offset += paragraph.len();
        }
        let mut additions = Vec::new();
        for (index, _) in self.data.shaped_text.runs().iter().enumerate() {
            let slice = self.data.shaped_text.run_slice(index as u32);
            for atom in slice.atoms_start() {
                let bytes = slice.text_byte_range(atom.char_range());
                let Some(source) = text.get(bytes.clone()) else {
                    continue;
                };
                if !matches!(source, " " | "\u{a0}") || atom.advance() <= 0.0 {
                    continue;
                }
                let is_preserved = contains_range(preserved, &bytes);
                let is_protected = contains_range(protected, &bytes);
                let is_condensible_wrap =
                    contains_range(condensible_wraps, &bytes) && !is_protected;
                if is_preserved && !is_condensible_wrap {
                    continue;
                }
                let cluster = atom.shaped_clusters_range().start as usize;
                let existing = self
                    .data
                    .cluster_spacing
                    .get(cluster)
                    .copied()
                    .unwrap_or(Gaps::ZERO);
                // Scale the effective space including letter and CSS word
                // spacing. Keep Reader's signed tracking extension safe.
                let measured = atom.advance()
                    + existing.total()
                    + self.data.runs[index].spacing.letter
                    + self.data.runs[index].spacing.word;
                let natural = measured.max(0.0);
                // CREngine measures glyph advances as whole pixels
                // (`FONT_METRIC_TO_PX`, lvfntman.cpp) and scales a space with
                // integer `char_width * percent / 100` (lvtextfm.cpp). Match
                // that: round the natural width, then truncate the scaled one.
                let cre_natural = natural.round();
                let cre_scaled = (cre_natural * f32::from(scaling) / 100.0).floor();
                // Preserve Reader's exact 100% painted-width identity, but use
                // CRE's whole-pixel scaled space when calculating fit capacity.
                let scaled = if scaling == 100 { natural } else { cre_scaled };
                let lock_at = locked.partition_point(|range| range.end <= bytes.start);
                let is_locked = locked
                    .get(lock_at)
                    .is_some_and(|range| range.contains(&bytes.start));
                let eligible = bytes.end < text.len()
                    && !matches!(text[bytes.end..].chars().next(), Some(' ' | '\u{a0}'))
                    && !is_locked;
                // CREngine condenses by whole pixels: dw = width * (100 - min) / 100 in
                // integer math (lvtextfm.cpp getMaxCondensedSpaceTruncation).
                // Preserved soft-wrap spaces stay rigid unless the caller
                // explicitly classified that wrap as contour-condensible.
                // CRE computes its condensing budget from the already-scaled
                // width, even when the saved wrap keeps its natural painted
                // width in this pass. Unpreserved spaces belong to the
                // currently fitted line and retain ordinary CRE behavior.
                let capacity =
                    if eligible && !is_protected && (!is_preserved || is_condensible_wrap) {
                        let condensing = (cre_scaled * f32::from(100 - minimum) / 100.0).floor();
                        if is_preserved && is_condensible_wrap {
                            // A preserved contour gap is still painted at its
                            // natural width until the fitter needs to spend it.
                            // Include the percentage-scaling reduction as well as
                            // CRE's condensing allowance so its effective floor is
                            // the configured minimum of the scaled width.
                            (cre_natural - cre_scaled + condensing).max(0.0)
                        } else {
                            condensing
                        }
                    } else {
                        0.0
                    };
                let delta = if is_preserved { 0.0 } else { scaled - measured };
                additions.push((cluster, delta, capacity));
            }
        }
        let mut applied = false;
        for (cluster, delta, capacity) in additions {
            if delta != 0.0 {
                applied = true;
                self.data
                    .cluster_spacing
                    .resize(self.data.cluster_spacing.len().max(cluster + 1), Gaps::ZERO);
                self.data.cluster_spacing[cluster].after += delta;
            }
            if capacity > 0.0 {
                applied = true;
                self.data
                    .space_shrink
                    .resize(self.data.space_shrink.len().max(cluster + 1), 0.0);
                self.data.space_shrink[cluster] = capacity;
            }
        }
        applied
    }
}

fn contains_range(ranges: &[Range<usize>], value: &Range<usize>) -> bool {
    let at = ranges.partition_point(|range| range.end <= value.start);
    ranges
        .get(at)
        .is_some_and(|range| range.start <= value.start && range.end >= value.end)
}

// Leading spaces and the gap following a lone opening dialogue/quotation mark
// retain alignment while normal spaces later in the paragraph remain flexible.
fn locked_prefix(text: &str) -> usize {
    let mut end = 0;
    let mut chars = text.char_indices().peekable();
    while let Some(&(at, ch)) = chars.peek() {
        if matches!(ch, ' ' | '\u{a0}') {
            end = at + ch.len_utf8();
            chars.next();
            continue;
        }
        if !opening_mark(ch) {
            break;
        }
        chars.next();
        if chars
            .peek()
            .is_none_or(|&(_, next)| !matches!(next, ' ' | '\u{a0}'))
        {
            break;
        }
        end = at + ch.len_utf8();
    }
    end
}

fn opening_mark(ch: char) -> bool {
    matches!(ch, '\u{2010}'..='\u{2027}' | '\u{2032}'..='\u{205e}' | '*'..='/' | '\u{ab}' | '\u{bb}' | '"' | '\'' | '#')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_collision_guard_matches_cre_cursive_script_set() {
        let scripts = CodePointMapData::<Script>::new();
        for text in [
            "ا", // Arabic
            "ߊ", // Nko
            "𐮀", // Psalter Pahlavi
            "ࡀ", // Mandaic
            "ᠠ", // Mongolian
            "ꡀ", // Phags Pa
            "अ", // Devanagari
            "অ", // Bengali
            "ਅ", // Gurmukhi
            "𑘀", // Modi
            "𑆃", // Sharada
            "ꠀ", // Syloti Nagri
            "𑒀", // Tirhuta
            "ᚁ", // Ogham
        ] {
            assert!(
                range_has_cre_script_locked_spacing(text, &(0..text.len()), &scripts),
                "{text}"
            );
        }
        for text in ["a", "א", "漢", "\u{200d}", "\u{064b}"] {
            assert!(
                !range_has_cre_script_locked_spacing(text, &(0..text.len()), &scripts),
                "{text}"
            );
        }
    }

    #[test]
    fn cursive_script_inside_the_visual_word_locks_the_whole_word() {
        let scripts = CodePointMapData::<Script>::new();
        let mixed_script_word = "aؠb";
        assert!(range_has_cre_script_locked_spacing(
            mixed_script_word,
            &(0..mixed_script_word.len()),
            &scripts
        ));
        assert!(!range_has_cre_script_locked_spacing(
            mixed_script_word,
            &(0..1),
            &scripts
        ));
        assert!(range_has_cre_script_locked_spacing(
            mixed_script_word,
            &(1..3),
            &scripts
        ));
    }

    #[test]
    fn dialogue_prefix_detection_uses_cre_opening_character_ranges() {
        assert!(is_cre_dialogue_marker("—"));
        assert!(is_cre_dialogue_marker("—\""));
        assert!(is_cre_dialogue_marker("«"));
        assert!(!is_cre_dialogue_marker("—word"));
        assert!(!is_cre_dialogue_marker("word"));
        assert!(!is_cre_dialogue_marker(""));
    }

    #[test]
    fn dialogue_prefix_boundary_uses_logical_order_and_only_the_locked_prefix() {
        let text = "  — hello world";
        let paragraph = 0..text.len();
        assert!(cre_dialogue_prefix_source_boundary(
            text,
            &paragraph,
            &(2..5),
            &(6..11),
        ));
        // The visual order of an RTL line is the reverse of this source order.
        assert!(cre_dialogue_prefix_source_boundary(
            text,
            &paragraph,
            &(6..11),
            &(2..5),
        ));
        assert!(!cre_dialogue_prefix_source_boundary(
            text,
            &paragraph,
            &(12..15),
            &(6..11),
        ));
        let repeated_marks = "—— hello";
        assert!(!cre_dialogue_prefix_source_boundary(
            repeated_marks,
            &(0..repeated_marks.len()),
            &(0..6),
            &(7..repeated_marks.len()),
        ));
    }

    #[test]
    fn prefix_locks_leading_and_single_dialogue_marks_without_locking_words() {
        assert_eq!(locked_prefix("\u{a0}  word space"), 4);
        assert_eq!(locked_prefix("— \" word space"), 6);
        assert_eq!(locked_prefix("ordinary word"), 0);
        assert_eq!(locked_prefix("—— word"), 0);
    }

    #[test]
    fn collision_extra_budget_does_not_reuse_normal_space_shrink() {
        let (allocation, spent) = allocate_collision_space_shrink(&[(7, 10.0, 1.0)], 12.0);
        assert_eq!(allocation, vec![(7, 10.0), (7, 1.0)]);
        assert_eq!(spent, 11.0);

        let (allocation, spent) =
            allocate_collision_space_shrink(&[(2, 5.0, 1.0), (9, 5.0, 1.0)], 12.0);
        assert_eq!(allocation, vec![(2, 5.0), (9, 5.0), (2, 1.0), (9, 1.0)]);
        assert_eq!(spent, 12.0);
    }
}
