// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use crate::FontData;
use crate::layout::cluster::Cluster;
use crate::layout::data::{LineItemData, RunData, SoftHyphen};
use crate::layout::layout::Layout;
use crate::layout::spacing::{EffectiveSpacing, Gaps, Justification};
use crate::style::Brush;

use core::ops::Range;
use fontique::Synthesis;
use parley_engine::{
    Atom, Atoms, FontMetrics, Glyph, Graphemes, NormalizedCoord, ShapedClusterGlyphs, ShapedRun,
    ShapedSlice,
};

/// Sequence of clusters with a single font and style.
pub struct Run<'a, B: Brush> {
    pub(crate) layout: &'a Layout<B>,
    /// The index of the line this run is part of.
    pub(crate) line_index: u32,
    /// The index of the run within the line it is part of.
    pub(crate) index: u32,
    /// The index of the shaped run within [`parley_engine::ShapedText`].
    pub(crate) shaped_text_run_index: u32,
    pub(crate) shaped: &'a ShapedRun,
    pub(crate) data: &'a RunData,
    pub(crate) line_data: Option<&'a LineItemData>,
    /// Shaped cluster bounds for a generated glyph that is painted but is not
    /// part of the line's source text.
    pub(crate) synthetic_clusters: Option<(u32, u32)>,
    /// Empty source range for generated glyphs.
    pub(crate) synthetic_text_range: Option<(usize, usize)>,
}

// `Run` is `Copy` and `Clone` regardless of `B`.
impl<B: Brush> Copy for Run<'_, B> {}
impl<B: Brush> Clone for Run<'_, B> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, B: Brush> Run<'a, B> {
    #[expect(clippy::cast_possible_truncation, reason = "deferred")]
    pub(crate) fn new(
        layout: &'a Layout<B>,
        line_index: u32,
        index: u32,
        run_index: usize,
        line_data: Option<&'a LineItemData>,
    ) -> Self {
        Self {
            layout,
            line_index,
            index,
            shaped_text_run_index: run_index as u32,
            shaped: &layout.data.shaped_text.runs()[run_index],
            data: &layout.data.runs[run_index],
            line_data,
            synthetic_clusters: None,
            synthetic_text_range: None,
        }
    }

    /// Borrow the shaped content of this run as a slice.
    ///
    /// Note this covers the whole shaped run even when this [`Run`] is scoped to a line. Also see
    /// [`Self::line_slice`].
    pub(crate) fn full_slice(&self) -> ShapedSlice<'a> {
        self.layout
            .data
            .shaped_text
            .run_slice(self.shaped_text_run_index)
    }

    /// Borrow the shaped content of this run as a slice, narrowed to this [`Run`]'s line.
    pub(crate) fn line_slice(&self) -> ShapedSlice<'a> {
        let slice = self.full_slice();
        if let Some((start, end)) = self.synthetic_clusters {
            return slice.narrow(start..end);
        }
        match self.line_data {
            Some(line_data) => slice.narrow(line_data.shaped_cluster_range.clone()),
            None => slice,
        }
    }

    /// Returns the index of the run within the line.
    pub fn index(&self) -> usize {
        self.index as usize
    }

    /// Returns the font for the run.
    pub fn font(&self) -> &FontData {
        &self
            .layout
            .data
            .shaped_text
            .fonts()
            .get(self.shaped.font_index)
            .unwrap()
            .font
    }

    /// Returns the font size for the run.
    pub fn font_size(&self) -> f32 {
        self.shaped.font_size
    }

    /// Returns the font attributes for the run.
    pub fn font_attrs(&self) -> &fontique::Attributes {
        &self.data.font_attrs
    }

    /// Returns the synthesis suggestions for the font associated with the run.
    pub fn synthesis(&self) -> Synthesis {
        self.data.synthesis
    }

    /// Returns the normalized variation coordinates for the font associated
    /// with the run.
    pub fn normalized_coords(&self) -> &[NormalizedCoord] {
        self.layout
            .data
            .shaped_text
            .normalized_coords()
            .get(self.shaped.normalized_coords_range.clone())
            .unwrap_or(&[])
    }

    /// Returns metrics for the run.
    pub fn font_metrics(&self) -> &FontMetrics {
        &self.shaped.font_metrics
    }

    #[inline]
    pub(crate) fn line_spacing(&self) -> EffectiveSpacing<'a> {
        let layout = &self.layout.data;
        if self.synthetic_clusters.is_some() {
            return EffectiveSpacing::new(
                self.data.spacing,
                Justification::NONE,
                &layout.cluster_spacing,
            )
            .with_cluster_justification(&layout.cluster_justification)
            .with_cluster_justification_disabled(&layout.cluster_justification_disabled);
        }
        if self.line_data.is_some() {
            let line = &layout.lines[self.line_index as usize];
            EffectiveSpacing::new(
                self.data.spacing,
                line.justification,
                &layout.cluster_spacing,
            )
            .with_cluster_justification(&layout.cluster_justification)
            .with_cluster_justification_disabled(&layout.cluster_justification_disabled)
            .with_fast_kerning(&layout.fast_pair_gaps, line.first_cluster)
            .with_expansion(&layout.expanded_gaps[line.expanded_gaps.clone()])
            .with_line_shrinks(&layout.line_shrinks[line.line_shrinks.clone()])
        } else {
            EffectiveSpacing::new(
                self.data.spacing,
                Justification::NONE,
                &layout.cluster_spacing,
            )
            .with_cluster_justification(&layout.cluster_justification)
            .with_cluster_justification_disabled(&layout.cluster_justification_disabled)
            .with_fast_kerning(
                &layout.fast_pair_gaps,
                self.shaped.shaped_clusters_range.start,
            )
        }
    }

    /// Returns the advance for the run.
    ///
    /// This includes the additional advances inserted for word spacing, letter spacing, and, if the
    /// layout has been [aligned](Layout::align) with [`Justify`](crate::Alignment::Justify), the
    /// justification.
    pub fn advance(&self) -> f32 {
        let spacing = self.line_spacing();
        let slice = self.line_slice();
        if self.cre_pixel_advances() {
            // Lines fitted in CRE pixel mode position glyphs by rounded
            // advances; report the same width so cluster offsets and hit
            // testing step over this run exactly as it was painted.
            let decoration = self
                .soft_hyphen(slice.shaped_clusters_range())
                .map_or(0.0, |hyphen| hyphen.glyph.advance.round());
            return slice
                .atoms_start()
                .map(|atom| spacing.cre_pixel_atom_advance(&atom))
                .sum::<f32>()
                + decoration;
        }
        let decoration = self
            .soft_hyphen(slice.shaped_clusters_range())
            .map_or(0.0, |hyphen| hyphen.glyph.advance);
        spacing.slice_advance(slice) + decoration
    }

    pub(crate) fn soft_hyphen(&self, clusters: Range<u32>) -> Option<SoftHyphen> {
        self.line_data?;
        let data = &self.layout.data;
        let index = data.lines.get(self.line_index as usize)?.soft_hyphen?.get() as usize - 1;
        let hyphen = data.soft_hyphens.get(index)?;
        clusters.contains(&hyphen.cluster).then_some(SoftHyphen {
            append: hyphen.append,
            cluster: hyphen.cluster,
            glyph: hyphen.glyph?,
        })
    }

    /// Returns the original text range for the run.
    pub fn text_range(&self) -> Range<usize> {
        if let Some((start, end)) = self.synthetic_text_range {
            return start..end;
        }
        self.line_data
            .map(|d| &d.text_range)
            .unwrap_or(&self.shaped.range.byte_range)
            .clone()
    }

    /// Returns `true` if the run has right-to-left directionality.
    pub fn is_rtl(&self) -> bool {
        self.shaped.bidi_level.is_rtl()
    }

    /// Returns the cluster range for the run.
    ///
    /// The indices are grapheme cluster indices, relative to the shaped run this [`Run`] belongs
    /// to: for a run scoped to a line, this is the sub-range of the shaped run's clusters that fall
    /// on that line; otherwise it covers all of the shaped run's clusters.
    ///
    /// Note this counts the shaped run's clusters, so the cost is linear in the shaped run's
    /// length.
    pub fn cluster_range(&self) -> Range<usize> {
        let start = match self.line_data {
            Some(line_data) => count_graphemes(self.full_slice().narrow(
                self.shaped.shaped_clusters_range.start..line_data.shaped_cluster_range.start,
            )),
            None => 0,
        };
        start..start + self.len()
    }

    /// Returns the number of clusters in the run.
    ///
    /// Note this counts the run's clusters, so the cost is linear in the run's length. To check
    /// whether the run has any clusters, use [`Self::is_empty`].
    pub fn len(&self) -> usize {
        count_graphemes(self.line_slice())
    }

    /// Returns `true` if the run is empty.
    pub fn is_empty(&self) -> bool {
        self.line_slice().shaped_clusters_range().is_empty()
    }

    /// Returns the cluster at the specified logical index.
    ///
    /// Note this walks the run's clusters, so the cost is `O(index)`.
    pub fn get(&self, index: usize) -> Option<Cluster<'a, B>> {
        Clusters::new(*self, false).nth(index)
    }

    /// Returns an iterator over the clusters in logical order.
    pub fn clusters(&self) -> impl Iterator<Item = Cluster<'a, B>> + Clone + use<'a, B> {
        Clusters::new(*self, false)
    }

    /// Returns an iterator over the clusters in visual order.
    pub fn visual_clusters(&self) -> impl Iterator<Item = Cluster<'a, B>> + Clone + use<'a, B> {
        Clusters::new(*self, self.is_rtl())
    }

    /// Returns an iterator over the clusters in reverse visual order.
    pub(crate) fn visual_clusters_rev(
        &self,
    ) -> impl Iterator<Item = Cluster<'a, B>> + Clone + use<'a, B> {
        Clusters::new(*self, !self.is_rtl())
    }

    /// The cluster containing the character at `char_index`.
    ///
    /// Returns `None` if `char_index` is not within this run.
    pub(crate) fn cluster_containing_char(&self, char_index: u32) -> Option<Cluster<'a, B>> {
        let atom = self.line_slice().atom_at_char(char_index)?;
        let grapheme = atom
            .graphemes_start()
            .find(|grapheme| grapheme.char_range().contains(&char_index))?;
        Some(Cluster {
            run: *self,
            atom,
            grapheme,
        })
    }

    /// The cluster containing the source text byte at `text_byte`.
    ///
    /// Returns `None` if `text_byte` is not within this run.
    pub(crate) fn cluster_at_text_byte(&self, text_byte: usize) -> Option<Cluster<'a, B>> {
        let slice = self.line_slice();
        let atom = slice.atom_at_text_byte(u32::try_from(text_byte).ok()?)?;
        let grapheme = atom
            .graphemes_start()
            .find(|grapheme| slice.text_byte_range(grapheme.char_range()).end > text_byte)?;
        Some(Cluster {
            run: *self,
            atom,
            grapheme,
        })
    }

    /// An iterator over the glyphs in `shaped_clusters` in visual left-to-right order.
    ///
    /// This includes additional spacing from [`EffectiveSpacing`].
    ///
    /// `shaped_clusters` indexes into the shaped run this [`Run`] belongs to, and must be
    /// atom-aligned.
    pub(crate) fn glyphs_in(self, shaped_clusters: Range<u32>) -> Glyphs<'a> {
        Glyphs::new(
            self.full_slice().narrow(shaped_clusters.clone()),
            self.is_rtl(),
            self.line_spacing(),
            self.soft_hyphen(shaped_clusters),
            self.cre_pixel_advances(),
        )
    }

    pub(crate) fn glyphs_with_clusters_in(
        self,
        shaped_clusters: Range<u32>,
    ) -> GlyphsWithClusters<'a> {
        GlyphsWithClusters(Glyphs::new(
            self.full_slice().narrow(shaped_clusters.clone()),
            self.is_rtl(),
            self.line_spacing(),
            self.soft_hyphen(shaped_clusters),
            self.cre_pixel_advances(),
        ))
    }

    /// Whether this line uses CRE's whole-pixel glyph advances for both
    /// fitting and positioned glyphs.
    pub(crate) fn cre_pixel_advances(self) -> bool {
        (self.line_data.is_some() || self.synthetic_clusters.is_some())
            && self
                .layout
                .data
                .lines
                .get(self.line_index as usize)
                .is_some_and(|line| line.cre_pixel_advances)
    }

    /// Whether a shaped cluster is a tab. A tab is placed by tab stops and
    /// draws nothing; most fonts map it to their missing-glyph box.
    pub(crate) fn cluster_is_tab(self, cluster: u32) -> bool {
        let shaped = &self.layout.data.shaped_text;
        shaped
            .shaped_clusters()
            .get(cluster as usize)
            .and_then(|cluster| shaped.characters().get(cluster.chars_range().start as usize))
            .is_some_and(|character| {
                character.whitespace == parley_engine::shape::Whitespace::Tab
            })
    }

    pub(crate) fn glyph_x_scale(self, cluster: u32) -> f32 {
        let index = cluster as usize;
        if !self
            .layout
            .data
            .space_shrink_scales_glyph
            .get(index)
            .copied()
            .unwrap_or(false)
        {
            return 1.0;
        }
        let Some(line) = self.layout.data.lines.get(self.line_index as usize) else {
            return 1.0;
        };
        let scales = &self.layout.data.line_glyph_scales[line.line_glyph_scales.clone()];
        scales
            .binary_search_by_key(&cluster, |(candidate, _)| *candidate)
            .ok()
            .and_then(|at| scales.get(at))
            .map_or(1.0, |(_, scale)| *scale)
    }

    pub(crate) fn has_glyph_x_scales(self) -> bool {
        let Some(line) = self.layout.data.lines.get(self.line_index as usize) else {
            return false;
        };
        let scales = &self.layout.data.line_glyph_scales[line.line_glyph_scales.clone()];
        let clusters = self.line_slice().shaped_clusters_range();
        scales.iter().any(|(cluster, _)| clusters.contains(cluster))
    }
}

/// An iterator over the glyphs of a range of shaped clusters, in visual left-to-right order.
///
/// See [`Run::glyphs_in`].
#[derive(Clone)]
pub(crate) struct Glyphs<'a> {
    /// The slice of shaped text narrowed to the shaped clusters being iterated.
    slice: ShapedSlice<'a>,
    is_rtl: bool,
    /// The spacing to apply, if any. Without spacing, atoms are not tracked.
    spacing: Option<EffectiveSpacing<'a>>,
    /// The shaped clusters not yet visited: all of `slice`'s clusters without spacing, otherwise
    /// those of the current atom. Visited in logical order for LTR text and in reverse for RTL.
    shaped_clusters: Range<u32>,
    /// The not-yet-yielded glyphs of the current shaped cluster.
    glyphs: ShapedClusterGlyphs<'a>,
    soft_hyphen: Option<SoftHyphen>,
    substitution: Option<Glyph>,
    /// The gaps around the current atom; only meaningful with `spacing`.
    gaps: Gaps,
    /// The index within the current atom of the next glyph to yield. The first one gets
    /// `gaps.before`.
    atom_glyph: usize,
    /// The number of glyphs of the current atom. The last one gets `gaps.after`.
    atom_glyph_count: usize,
    /// Shaped cluster key for glyph-width adjustments on the current atom.
    current_cluster: u32,
    /// Round shaped glyph advances before accumulating positions on lines
    /// fitted with CRE's whole-pixel metrics.
    cre_pixel_advances: bool,
}

impl<'a> Glyphs<'a> {
    fn new(
        slice: ShapedSlice<'a>,
        is_rtl: bool,
        spacing: EffectiveSpacing<'a>,
        soft_hyphen: Option<SoftHyphen>,
        cre_pixel_advances: bool,
    ) -> Self {
        let clusters = slice.shaped_clusters_range();
        Self {
            slice,
            is_rtl,
            spacing: (!spacing.is_zero()).then_some(spacing),
            shaped_clusters: if spacing.is_zero() {
                clusters
            } else {
                // With spacing, clusters are visited atom by atom: start out on no atom, at the
                // visually leftmost edge of the slice.
                if is_rtl {
                    clusters.end..clusters.end
                } else {
                    clusters.start..clusters.start
                }
            },
            glyphs: ShapedClusterGlyphs::empty(),
            soft_hyphen,
            substitution: None,
            gaps: Gaps::ZERO,
            atom_glyph: 0,
            atom_glyph_count: 0,
            current_cluster: 0,
            cre_pixel_advances,
        }
    }

    pub(crate) fn next_with_cluster(&mut self) -> Option<(Glyph, u32)> {
        loop {
            if let Some(mut glyph) = self.glyphs.next().or_else(|| self.substitution.take()) {
                if self.spacing.is_some() {
                    let before = if self.atom_glyph == 0 {
                        glyph.x += self.gaps.before;
                        self.gaps.before
                    } else {
                        0.0
                    };
                    self.atom_glyph += 1;
                    let after = if self.atom_glyph == self.atom_glyph_count {
                        self.gaps.after
                    } else {
                        0.0
                    };
                    glyph.advance = if self.cre_pixel_advances {
                        glyph.advance.round() + before + after
                    } else {
                        glyph.advance + before + after
                    };
                } else if self.cre_pixel_advances {
                    glyph.advance = glyph.advance.round();
                }
                return Some((glyph, self.current_cluster));
            }

            let cluster = if self.is_rtl {
                self.shaped_clusters.next_back()
            } else {
                self.shaped_clusters.next()
            };
            if let Some(cluster) = cluster {
                if self.spacing.is_none() {
                    self.current_cluster = cluster;
                }
                if let Some(hyphen) = self.soft_hyphen.filter(|hyphen| hyphen.cluster == cluster) {
                    self.glyphs = if hyphen.append {
                        self.slice.shaped_cluster_glyphs(cluster)
                    } else {
                        ShapedClusterGlyphs::empty()
                    };
                    self.substitution = Some(hyphen.glyph);
                } else {
                    self.glyphs = self.slice.shaped_cluster_glyphs(cluster);
                }
                continue;
            }

            // Without spacing, that was the last cluster. With spacing, it was the last cluster of
            // the current atom; move on to the next atom.
            let spacing = self.spacing?;
            let atom = if self.is_rtl {
                self.slice.atoms_from(self.shaped_clusters.start).prev()
            } else {
                self.slice.atoms_from(self.shaped_clusters.end).next()
            }?;
            self.shaped_clusters = atom.shaped_clusters_range();
            self.current_cluster = atom.shaped_clusters_range().start;
            self.gaps = spacing.gaps(&atom);
            self.atom_glyph = 0;
            let original_count = || {
                atom.shaped_clusters()
                    .iter()
                    .map(|cluster| usize::from(cluster.glyph_len()))
                    .sum::<usize>()
            };
            self.atom_glyph_count = match self
                .soft_hyphen
                .filter(|hyphen| self.shaped_clusters.contains(&hyphen.cluster))
            {
                Some(hyphen) if hyphen.append => original_count() + 1,
                Some(_) => 1,
                None => original_count(),
            };
        }
    }
}

#[derive(Clone)]
pub(crate) struct GlyphsWithClusters<'a>(Glyphs<'a>);

impl Iterator for GlyphsWithClusters<'_> {
    type Item = (Glyph, u32);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_with_cluster()
    }
}

impl Iterator for Glyphs<'_> {
    type Item = Glyph;

    #[inline]
    fn next(&mut self) -> Option<Glyph> {
        self.next_with_cluster().map(|(glyph, _)| glyph)
    }
}

/// An iterator over a [`Run`]'s clusters.
///
/// This walks the run's graphemes. Each grapheme is one [`Cluster`].
struct Clusters<'a, B: Brush> {
    run: Run<'a, B>,
    /// Cursor over the run's (line-scoped) atoms.
    atoms: Atoms<'a>,
    /// Grapheme cursor over the run's (line-scoped) slice.
    graphemes: Graphemes<'a>,
    /// The atom containing the most recently yielded grapheme; `None` before the first grapheme.
    atom: Option<Atom<'a>>,
    /// Whether iteration is in reverse logical order.
    rev: bool,
}

impl<'a, B: Brush> Clusters<'a, B> {
    fn new(run: Run<'a, B>, rev: bool) -> Self {
        let slice = run.line_slice();
        Self {
            run,
            atoms: if rev {
                slice.atoms_end()
            } else {
                slice.atoms_start()
            },
            graphemes: if rev {
                slice.graphemes_end()
            } else {
                slice.graphemes_start()
            },
            atom: None,
            rev,
        }
    }
}

impl<B: Brush> Clone for Clusters<'_, B> {
    fn clone(&self) -> Self {
        Self {
            run: self.run,
            atoms: self.atoms,
            graphemes: self.graphemes,
            atom: self.atom,
            rev: self.rev,
        }
    }
}

impl<'a, B: Brush> Iterator for Clusters<'a, B> {
    type Item = Cluster<'a, B>;

    fn next(&mut self) -> Option<Self::Item> {
        let grapheme = if self.rev {
            self.graphemes.prev()?
        } else {
            self.graphemes.next()?
        };
        let entered_new_atom = if self.rev {
            grapheme.is_atom_end()
        } else {
            grapheme.is_atom_start()
        };
        if entered_new_atom {
            self.atom = if self.rev {
                self.atoms.prev()
            } else {
                self.atoms.next()
            };
        }
        let atom = self.atom.expect(
            "The first call to `next` should always be an atom edge, so this should always be set at this point.",
        );
        Some(Cluster {
            run: self.run,
            atom,
            grapheme,
        })
    }
}

/// The number of graphemes in `slice`.
///
/// This is `O(n)` in the slice's characters.
fn count_graphemes(slice: ShapedSlice<'_>) -> usize {
    slice
        .characters()
        .iter()
        .filter(|character| character.grapheme_start)
        .count()
}
