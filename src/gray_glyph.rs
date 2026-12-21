mod tiled;
use std::collections::{HashMap, hash_map::Entry};
use std::ops::Range;
use std::sync::Arc;

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use parley::{FontData, GlyphRun};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{NormalizedCoord, Size},
    outline::{
        DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target,
    },
};

use crate::FontHinting;

const CACHE_BYTES: usize = 2 * 1024 * 1024;
const ENTRY_OVERHEAD: usize = 128;
const MAX_FACES: usize = 64;
const MAX_AXES: usize = 64;
const MAX_SEGMENTS: usize = 8192;
const MAX_EDGE: usize = 300;
const MAX_OUTLINE_OFFSET: f32 = 4_096.0;
const MAX_MASK_BYTES: usize = 64 * 1024;
const X_PHASES: i32 = 4;
const MAX_VIEWPORT_EDGE: usize = 4_096;

#[derive(Hash, PartialEq, Eq)]
struct FaceKey {
    font: u64,
    index: u32,
    size: u32,
    variations: Vec<i16>,
    skew: u32,
    clockwise: bool,
    strength: u32,
    transform: [u32; 4],
}

struct GlyphStyle<'a> {
    font: &'a FontData,
    size: f32,
    variations: Vec<i16>,
    skew: f32,
    clockwise: bool,
    strength: f32,
    transform: [f32; 4],
}

#[derive(Clone, Copy)]
struct Ink<'a> {
    gray: u8,
    opacity: u8,
    contrast: bool,
    gamma: &'a [u8; 256],
}

#[derive(Default)]
struct Mask {
    left: i32,
    top: i32,
    width: usize,
    alpha: Vec<u8>,
}

/// A chapter-local cache of compact grayscale masks for scalable outlines.
/// Horizontal positions retain quarter-pixel phases. Baselines snap to pixels.
#[derive(Default)]
pub(crate) struct GlyphCache {
    large_outlines: bool,
    paint_error: Option<&'static str>,
    hinting: FontHinting,
    font_weights: Arc<HashMap<u64, f32>>,
    faces: HashMap<FaceKey, HashMap<(u32, u8), Mask>>,
    bytes: usize,
    full: bool,
}

impl GlyphCache {
    #[cfg(feature = "kindle")]
    pub(crate) fn release_masks(&mut self) {
        self.faces.clear();
        self.bytes = 0;
        self.full = false;
        self.paint_error = None;
    }

    pub(crate) fn with_hinting(
        large_outlines: bool,
        hinting: FontHinting,
        font_weights: Arc<HashMap<u64, f32>>,
    ) -> Self {
        Self {
            large_outlines,
            hinting,
            font_weights,
            ..Self::default()
        }
    }

    pub(crate) fn begin_paint(&mut self) {
        self.paint_error = None;
    }
    pub(crate) fn check_paint(&self) -> crate::Result<()> {
        match self.paint_error {
            Some(message) => Err(message.into()),
            None => Ok(()),
        }
    }

    pub(crate) fn draw_run(
        &mut self,
        page: &mut [u8],
        stride: usize,
        columns: &Range<usize>,
        origin: (f32, f32),
        glyphs: &GlyphRun<'_, crate::parley_layout::PaintBrush>,
        contrast: bool,
        gamma: u8,
    ) {
        let run = glyphs.run();
        let synthesis = run.synthesis();
        let style = GlyphStyle {
            font: run.font(),
            size: run.font_size(),
            variations: run
                .normalized_coords()
                .iter()
                .map(|coord| coord.to_bits())
                .collect(),
            skew: synthesis.skew().unwrap_or(0.0),
            clockwise: false,
            strength: crate::font_synthesis::strength(
                run.font(),
                run.font_attrs().weight.value(),
                run.font_size(),
                &self.font_weights,
            ),
            transform: [1.0, 0.0, 0.0, 1.0],
        };
        let ink = Ink {
            gray: glyphs
                .style()
                .brush
                .link_ink
                .or_else(|| {
                    if contrast {
                        None
                    } else {
                        glyphs.style().brush.text_ink
                    }
                })
                .unwrap_or(0),
            opacity: u8::MAX,
            contrast,
            gamma: crate::font_render::gamma_table(gamma),
        };
        if !glyphs.has_x_scaled_glyphs() {
            // A tab is placed by tab stops and draws nothing.
            let positions = glyphs
                .positioned_glyphs_with_tabs()
                .filter(|(_, tab)| !tab)
                .map(|(glyph, _)| (glyph.id, origin.0 + glyph.x, origin.1 + glyph.y));
            self.draw_positioned(page, stride, columns, style, positions, ink);
            return;
        }

        let mut groups: Vec<(f32, Vec<(u32, f32, f32)>)> = Vec::new();
        for (glyph, x_scale) in glyphs.positioned_glyphs_with_x_scale() {
            let x_scale = if x_scale.is_finite() {
                x_scale.clamp(0.05, 1.0)
            } else {
                1.0
            };
            let position = (glyph.id, origin.0 + glyph.x, origin.1 + glyph.y);
            if let Some((scale, positions)) = groups.last_mut()
                && (*scale - x_scale).abs() <= f32::EPSILON
            {
                positions.push(position);
            } else {
                groups.push((x_scale, vec![position]));
            }
        }
        for (x_scale, positions) in groups {
            let mut scaled_style = GlyphStyle {
                font: style.font,
                size: style.size,
                variations: style.variations.clone(),
                skew: style.skew,
                clockwise: style.clockwise,
                strength: style.strength,
                transform: style.transform,
            };
            scaled_style.transform[0] *= x_scale;
            scaled_style.transform[1] *= x_scale;
            self.draw_positioned(
                page,
                stride,
                columns,
                scaled_style,
                positions.into_iter(),
                ink,
            );
        }
    }

    /// Paint an XPS run whose glyph IDs and origins are already resolved by
    /// the fixed-page reader. Positions are absolute viewport coordinates and
    /// use the same baseline convention as Parley positioned glyphs.
    pub(crate) fn draw_xps_glyphs(
        &mut self,
        page: &mut [u8],
        stride: usize,
        font: &FontData,
        size: f32,
        gray: u8,
        opacity: u8,
        skew: f32,
        strength: f32,
        transform: [f32; 4],
        glyphs: impl Iterator<Item = (u32, f32, f32)>,
    ) {
        let style = GlyphStyle {
            font,
            size,
            variations: Vec::new(),
            skew,
            clockwise: false,
            strength,
            transform,
        };
        self.draw_positioned(
            page,
            stride,
            &(0..stride),
            style,
            glyphs,
            Ink {
                gray,
                opacity,
                contrast: false,
                gamma: crate::font_render::gamma_table(crate::font_render::NORMAL_GAMMA),
            },
        );
    }

    pub(crate) fn draw_vertical(
        &mut self,
        page: &mut [u8],
        stride: usize,
        columns: &Range<usize>,
        glyph: crate::vertical_layout::PaintGlyph<'_>,
        contrast: bool,
        gamma: u8,
    ) {
        let style = GlyphStyle {
            font: glyph.font,
            size: glyph.size,
            variations: glyph
                .variations
                .iter()
                .map(|coord| coord.to_bits())
                .collect(),
            skew: 0.0,
            clockwise: glyph.clockwise,
            strength: glyph.strength,
            transform: [1.0, 0.0, 0.0, 1.0],
        };
        let position = (glyph.id, glyph.x - columns.start as f32, glyph.y);
        let ink = Ink {
            gray: glyph.ink,
            opacity: u8::MAX,
            contrast,
            gamma: crate::font_render::gamma_table(gamma),
        };
        self.draw_positioned(page, stride, columns, style, std::iter::once(position), ink);
    }

    fn draw_positioned(
        &mut self,
        page: &mut [u8],
        stride: usize,
        columns: &Range<usize>,
        style: GlyphStyle<'_>,
        glyphs: impl Iterator<Item = (u32, f32, f32)>,
        ink: Ink<'_>,
    ) {
        if stride == 0
            || stride > MAX_VIEWPORT_EDGE
            || page.len() / stride > MAX_VIEWPORT_EDGE
            || columns.is_empty()
            || columns.end > stride
            || style.variations.len() > MAX_AXES
            || !(1.0..=if self.large_outlines {
                340.0
            } else {
                MAX_EDGE as f32
            })
                .contains(&style.size)
        {
            if self.large_outlines {
                self.paint_error = Some("A font run exceeds Reader's paint bounds");
            }
            return;
        }
        if self.full || self.faces.len() >= MAX_FACES {
            self.faces.clear();
            self.bytes = 0;
            self.full = false;
        }

        let key = FaceKey {
            font: style.font.data.id(),
            index: style.font.index,
            size: style.size.to_bits(),
            variations: style.variations.clone(),
            skew: style.skew.to_bits(),
            clockwise: style.clockwise,
            strength: style.strength.to_bits(),
            transform: style.transform.map(f32::to_bits),
        };
        let face = self.faces.entry(key).or_default();
        let mut scaled_variations = None;
        // Reuse one hinting instance for misses in this run, without keeping additional
        // font-sized allocations in the bound on cached masks.
        let mut hinter = None;
        let reach = MAX_OUTLINE_OFFSET + MAX_EDGE as f32;
        let x_bounds = -reach..=stride as f32 + reach;
        let y_bounds = -reach..=(page.len() / stride) as f32 + reach;
        for (glyph, x, baseline) in glyphs {
            if !x_bounds.contains(&x) || !y_bounds.contains(&baseline) {
                continue;
            }
            let x = (x * X_PHASES as f32).round() as i32;
            let phase = x.rem_euclid(X_PHASES) as u8;
            let x = x.div_euclid(X_PHASES);
            let baseline = baseline.round() as i32;
            match face.entry((glyph, phase)) {
                Entry::Occupied(entry) => {
                    entry.get().blend(page, stride, columns, x, baseline, ink)
                }
                Entry::Vacant(entry) => {
                    let variations = scaled_variations.get_or_insert_with(|| {
                        style
                            .variations
                            .iter()
                            .map(|&coord| NormalizedCoord::from_bits(coord))
                            .collect::<Vec<_>>()
                    });
                    let hints = hinter
                        .get_or_insert_with(|| hinting_instance(self.hinting, &style, variations));
                    let mask = match rasterize(&style, glyph, phase, variations, hints.as_ref()) {
                        Some(mask) => mask,
                        None if self.large_outlines => {
                            if let Err(error) = tiled::paint(
                                page,
                                stride,
                                columns,
                                x,
                                baseline,
                                &style,
                                glyph,
                                phase,
                                variations,
                                hints.as_ref(),
                                ink,
                            ) {
                                self.paint_error = Some(error);
                            }
                            continue;
                        }
                        None => Mask::default(),
                    };
                    mask.blend(page, stride, columns, x, baseline, ink);
                    let cost = mask.alpha.len() + ENTRY_OVERHEAD;
                    if self.bytes + cost <= CACHE_BYTES {
                        self.bytes += cost;
                        entry.insert(mask);
                    } else {
                        self.full = true;
                    }
                }
            }
        }
    }
}

impl Mask {
    fn blend(
        &self,
        page: &mut [u8],
        stride: usize,
        columns: &Range<usize>,
        x: i32,
        y: i32,
        ink: Ink<'_>,
    ) {
        if self.alpha.is_empty() {
            return;
        }
        let x = x + self.left + columns.start as i32;
        let y = y + self.top;
        let visible_left = x.max(columns.start as i32);
        let visible_right = (x + self.width as i32).min(columns.end as i32);
        if visible_right <= visible_left {
            return;
        }
        let visible_top = y.max(0);
        let visible_bottom =
            (y + (self.alpha.len() / self.width) as i32).min((page.len() / stride) as i32);
        let width = (visible_right - visible_left) as usize;
        for row in visible_top..visible_bottom {
            let dst = row as usize * stride + visible_left as usize;
            let src = (row - y) as usize * self.width + (visible_left - x) as usize;
            let mask = &self.alpha[src..src + width];
            for (pixel, &alpha) in page[dst..dst + width].iter_mut().zip(mask) {
                let alpha = if ink.contrast {
                    alpha.saturating_add(alpha / 2)
                } else {
                    alpha
                };
                let alpha = ink.gamma[usize::from(alpha)];
                let alpha = ((u16::from(alpha) * u16::from(ink.opacity) + 127) / 255) as u8;
                if ink.gray == 0 && *pixel == 255 {
                    *pixel = 255 - alpha;
                } else if alpha != 0 {
                    let alpha = u16::from(alpha);
                    let gray = u16::from(ink.gray);
                    *pixel = ((u16::from(*pixel) * (255 - alpha) + gray * alpha + 127) / 255) as u8;
                }
            }
        }
    }
}

enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

fn synthesize_outline(outline: &Outline, strength: f32, _clockwise: bool) -> Option<Mask> {
    synthesize_affine_outline(outline, strength)
}

/// Synthesize bold in the font's own outline space, then apply the run's full
/// skew, rotation, and affine transform. This keeps anisotropic transforms
/// from turning an XPS bold simulation into a constant-width screen stroke.
fn synthesize_affine_outline(outline: &Outline, strength: f32) -> Option<Mask> {
    use kurbo::Point as CurvePoint;
    let [a, b, c, d] = outline.transform.map(f64::from);
    let determinant = a * d - b * c;
    if !determinant.is_finite() || determinant.abs() < 1.0e-8 {
        return None;
    }
    let source_point = |point: CurvePoint| {
        let x = point.x - f64::from(outline.phase);
        let y = point.y;
        let run_x = (d * x - c * y) / determinant;
        let run_y = (-b * x + a * y) / determinant;
        let (source_x, source_y) = if outline.clockwise {
            (run_y - run_x * f64::from(outline.skew), run_x)
        } else {
            (run_x + run_y * f64::from(outline.skew), -run_y)
        };
        (source_x.is_finite()
            && source_y.is_finite()
            && source_x.abs() <= f64::from(MAX_OUTLINE_OFFSET)
            && source_y.abs() <= f64::from(MAX_OUTLINE_OFFSET))
        .then_some(CurvePoint::new(source_x, source_y))
    };
    let path = outline_path(outline, source_point)?;
    // Bold expansion is defined before the run's shear/rotation, along the
    // font's normal horizontal bearing axis.
    let (path, border) = expand_outline_path(path, strength, false)?;
    let viewport_point = |point: CurvePoint| {
        let horizontal_x = point.x + point.y * f64::from(outline.skew);
        let (x, y) = if outline.clockwise {
            (point.y, horizontal_x)
        } else {
            (horizontal_x, -point.y)
        };
        CurvePoint::new(x * a + y * c + f64::from(outline.phase), x * b + y * d)
    };
    let path = map_bez_path(&path, |point| Some(viewport_point(point)))?;
    let border = map_bez_path(&border, |point| Some(viewport_point(point)))?;
    expanded_outline_mask(&path, &border, strength)
}

fn outline_path(
    outline: &Outline,
    mut map: impl FnMut(kurbo::Point) -> Option<kurbo::Point>,
) -> Option<kurbo::BezPath> {
    use kurbo::PathEl;
    let convert = |point: Point, map: &mut dyn FnMut(kurbo::Point) -> Option<kurbo::Point>| {
        map(kurbo::Point::new(f64::from(point.x), f64::from(point.y)))
    };
    let mut elements = Vec::with_capacity(outline.segments.len());
    for segment in &outline.segments {
        elements.push(match segment {
            Segment::Move(point) => PathEl::MoveTo(convert(*point, &mut map)?),
            Segment::Line(point) => PathEl::LineTo(convert(*point, &mut map)?),
            Segment::Quad(a, point) => {
                PathEl::QuadTo(convert(*a, &mut map)?, convert(*point, &mut map)?)
            }
            Segment::Cubic(a, b, point) => PathEl::CurveTo(
                convert(*a, &mut map)?,
                convert(*b, &mut map)?,
                convert(*point, &mut map)?,
            ),
            Segment::Close => PathEl::ClosePath,
        });
    }
    Some(kurbo::BezPath::from_vec(elements))
}

fn map_bez_path(
    path: &kurbo::BezPath,
    mut map: impl FnMut(kurbo::Point) -> Option<kurbo::Point>,
) -> Option<kurbo::BezPath> {
    use kurbo::PathEl;
    let mut elements = Vec::with_capacity(path.elements().len());
    for element in path.elements() {
        elements.push(match *element {
            PathEl::MoveTo(point) => PathEl::MoveTo(map(point)?),
            PathEl::LineTo(point) => PathEl::LineTo(map(point)?),
            PathEl::QuadTo(a, point) => PathEl::QuadTo(map(a)?, map(point)?),
            PathEl::CurveTo(a, b, point) => PathEl::CurveTo(map(a)?, map(b)?, map(point)?),
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    Some(kurbo::BezPath::from_vec(elements))
}

fn expand_outline_path(
    path: kurbo::BezPath,
    strength: f32,
    clockwise: bool,
) -> Option<(kurbo::BezPath, kurbo::BezPath)> {
    use kurbo::{Join, Point as CurvePoint, Shape, Stroke, StrokeOpts};
    if !strength.is_finite()
        || strength.abs() > 32.0
        || path.bounding_box().width() > f64::from(MAX_OUTLINE_OFFSET)
        || path.bounding_box().height() > f64::from(MAX_OUTLINE_OFFSET)
    {
        return None;
    }
    // Center the vertical stroke expansion while preserving the reference's
    // horizontal bearing convention. A clockwise run exchanges the two axes.
    let offset = f64::from(strength) / 2.0;
    let path = map_bez_path(&path, |p| {
        Some(CurvePoint::new(
            p.x + if clockwise { 0.0 } else { offset },
            p.y + if clockwise { offset } else { 0.0 },
        ))
    })?;
    let border = kurbo::stroke(
        path.elements().iter().copied(),
        &Stroke::new(f64::from(strength.abs())).with_join(Join::Miter),
        &StrokeOpts::default(),
        0.05,
    );
    if border.elements().len() > MAX_SEGMENTS * 8 {
        return None;
    }
    Some((path, border))
}

fn expanded_outline_mask(
    path: &kurbo::BezPath,
    border: &kurbo::BezPath,
    strength: f32,
) -> Option<Mask> {
    use kurbo::Shape;
    let bounds = path.bounding_box().union(border.bounding_box());
    let left = bounds.x0.floor();
    let top = bounds.y0.floor();
    let width = (bounds.x1.ceil() - left) as usize;
    let height = (bounds.y1.ceil() - top) as usize;
    if width == 0
        || height == 0
        || width > MAX_EDGE
        || height > MAX_EDGE
        || width * height > MAX_MASK_BYTES
    {
        return None;
    }
    let mut alpha = curve_mask(path.elements(), left, top, width, height);
    let boundary = curve_mask(border.elements(), left, top, width, height);
    for (pixel, edge) in alpha.iter_mut().zip(boundary) {
        let paper = 255 - u16::from(edge);
        *pixel = if strength > 0.0 {
            255 - (((255 - u16::from(*pixel)) * paper + 127) / 255) as u8
        } else {
            ((u16::from(*pixel) * paper + 127) / 255) as u8
        };
    }
    Some(Mask {
        left: left as i32,
        top: top as i32,
        width,
        alpha,
    })
}

pub(crate) fn curve_mask(
    path: &[kurbo::PathEl],
    left: f64,
    top: f64,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let mut raster = Rasterizer::new(width, height);
    let local = |p: kurbo::Point| point((p.x - left) as f32, (p.y - top) as f32);
    let mut first = point(0.0, 0.0);
    let mut previous = first;
    for segment in path {
        match *segment {
            kurbo::PathEl::MoveTo(p) => {
                first = local(p);
                previous = first;
            }
            kurbo::PathEl::LineTo(p) => {
                let p = local(p);
                raster.draw_line(previous, p);
                previous = p;
            }
            kurbo::PathEl::QuadTo(a, p) => {
                let p = local(p);
                raster.draw_quad(previous, local(a), p);
                previous = p;
            }
            kurbo::PathEl::CurveTo(a, b, p) => {
                let p = local(p);
                raster.draw_cubic(previous, local(a), local(b), p);
                previous = p;
            }
            kurbo::PathEl::ClosePath => raster.draw_line(previous, first),
        }
    }
    let mut alpha = vec![0; width * height];
    raster.for_each_pixel(|index, coverage| {
        alpha[index] = (coverage.min(1.0) * 255.0 + 0.5) as u8;
    });
    alpha
}

struct Outline {
    segments: Vec<Segment>,
    min: Point,
    max: Point,
    skew: f32,
    phase: f32,
    clockwise: bool,
    transform: [f32; 4],
    invalid: bool,
}

impl Outline {
    fn coordinate(&mut self, x: f32, y: f32) -> Point {
        let horizontal_x = x + y * self.skew;
        let (x, y) = if self.clockwise {
            (y, horizontal_x)
        } else {
            (horizontal_x, -y)
        };
        let transformed_x = x * self.transform[0] + y * self.transform[2] + self.phase;
        let transformed_y = x * self.transform[1] + y * self.transform[3];
        let (x, y) = (transformed_x, transformed_y);
        let permitted = -MAX_OUTLINE_OFFSET..=MAX_OUTLINE_OFFSET;
        if !permitted.contains(&x) || !permitted.contains(&y) {
            self.invalid = true;
        }
        self.min = point(self.min.x.min(x), self.min.y.min(y));
        self.max = point(self.max.x.max(x), self.max.y.max(y));
        point(x, y)
    }

    fn push(&mut self, segment: Segment) {
        if self.segments.len() == MAX_SEGMENTS {
            self.invalid = true;
        } else {
            self.segments.push(segment);
        }
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.coordinate(x, y);
        self.push(Segment::Move(p));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.coordinate(x, y);
        self.push(Segment::Line(p));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let control = self.coordinate(cx, cy);
        let end = self.coordinate(x, y);
        self.push(Segment::Quad(control, end));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let a = self.coordinate(cx0, cy0);
        let b = self.coordinate(cx1, cy1);
        let end = self.coordinate(x, y);
        self.push(Segment::Cubic(a, b, end));
    }

    fn close(&mut self) {
        self.push(Segment::Close);
    }
}

fn hinting_instance(
    hinting: FontHinting,
    style: &GlyphStyle<'_>,
    variations: &[NormalizedCoord],
) -> Option<HintingInstance> {
    let engine = match hinting {
        FontHinting::Off => return None,
        FontHinting::Native => Engine::Interpreter,
        FontHinting::Auto => Engine::Auto(None),
    };
    let face = FontRef::from_index(style.font.data.data(), style.font.index).ok()?;
    let options = HintingOptions {
        engine,
        target: Target::Smooth {
            mode: SmoothMode::Light,
            symmetric_rendering: false,
            preserve_linear_metrics: true,
        },
    };
    HintingInstance::new(
        &face.outline_glyphs(),
        Size::new(style.size),
        variations,
        options,
    )
    .ok()
}

fn rasterize(
    style: &GlyphStyle<'_>,
    glyph: u32,
    phase: u8,
    variations: &[NormalizedCoord],
    hints: Option<&HintingInstance>,
) -> Option<Mask> {
    let font = style.font;
    let size = style.size;
    let face = FontRef::from_index(font.data.data(), font.index).ok()?;
    let glyphs = face.outline_glyphs();
    let glyph = glyphs.get(GlyphId::new(glyph))?;
    let fresh_outline = || Outline {
        segments: Vec::new(),
        min: point(f32::INFINITY, f32::INFINITY),
        max: point(f32::NEG_INFINITY, f32::NEG_INFINITY),
        skew: style.skew.to_radians().tan(),
        phase: f32::from(phase) / X_PHASES as f32,
        clockwise: style.clockwise,
        transform: style.transform,
        invalid: false,
    };
    let mut outline = fresh_outline();
    let unhinted = || DrawSettings::unhinted(Size::new(size), variations);
    let settings = hints.map_or_else(unhinted, |hints| DrawSettings::hinted(hints, false));
    if glyph.draw(settings, &mut outline).is_err() {
        hints?;
        outline = fresh_outline();
        glyph.draw(unhinted(), &mut outline).ok()?;
    }
    if outline.invalid || outline.segments.is_empty() {
        return None;
    }
    if style.strength != 0.0 {
        return synthesize_outline(&outline, style.strength, style.clockwise);
    }

    let left = outline.min.x.floor();
    let top = outline.min.y.floor();
    let width = (outline.max.x.ceil() - left) as usize;
    let height = (outline.max.y.ceil() - top) as usize;
    if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
        return None;
    }
    if width * height > MAX_MASK_BYTES {
        return None;
    }

    let mut raster = Rasterizer::new(width, height);
    let local = |p: Point| point(p.x - left, p.y - top);
    let mut first = point(0.0, 0.0);
    let mut previous = first;
    for segment in outline.segments {
        match segment {
            Segment::Move(p) => {
                first = local(p);
                previous = first;
            }
            Segment::Line(p) => {
                let p = local(p);
                raster.draw_line(previous, p);
                previous = p;
            }
            Segment::Quad(a, p) => {
                let p = local(p);
                raster.draw_quad(previous, local(a), p);
                previous = p;
            }
            Segment::Cubic(a, b, p) => {
                let p = local(p);
                raster.draw_cubic(previous, local(a), local(b), p);
                previous = p;
            }
            Segment::Close => {
                raster.draw_line(previous, first);
                previous = first;
            }
        }
    }
    let mut alpha = vec![0; width * height];
    raster.for_each_pixel(|index, coverage| {
        alpha[index] = (coverage.min(1.0) * 255.0 + 0.5) as u8;
    });
    Some(Mask {
        left: left as i32,
        top: top as i32,
        width,
        alpha,
    })
}

#[cfg(test)]
mod logical_bound_tests {
    use super::*;

    #[test]
    fn bold_outline_expands_in_font_space_before_anisotropic_transforms() {
        let outline = Outline {
            segments: vec![
                Segment::Move(point(0.0, 0.0)),
                Segment::Line(point(20.0, 0.0)),
                Segment::Line(point(20.0, 5.0)),
                Segment::Line(point(0.0, 5.0)),
                Segment::Close,
            ],
            min: point(0.0, 0.0),
            max: point(20.0, 5.0),
            skew: 0.0,
            phase: 0.0,
            clockwise: false,
            transform: [2.0, 0.0, 0.0, 0.5],
            invalid: false,
        };
        let mask = synthesize_affine_outline(&outline, 2.0).unwrap();

        assert_eq!(mask.width, 24);
        assert_eq!(mask.alpha.len() / mask.width, 7);
    }

    #[test]
    fn fixed_xps_glyph_indices_paint_from_font_outlines() {
        let bytes = std::fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let font = FontData::new(parley::fontique::Blob::new(Arc::new(bytes)), 0);
        let face = FontRef::from_index(font.data.data(), font.index).unwrap();
        let glyph = face.charmap().map('A').unwrap().to_u32();
        let mut cache = GlyphCache::with_hinting(true, FontHinting::Off, Arc::default());
        let mut frame = vec![255; 200 * 200];
        cache.draw_xps_glyphs(
            &mut frame,
            200,
            &font,
            48.0,
            0,
            u8::MAX,
            0.0,
            0.0,
            [1.0, 0.0, 0.0, 1.0],
            std::iter::once((glyph, 24.0, 88.0)),
        );
        assert!(frame.iter().any(|pixel| *pixel < 255));

        let mut transformed = vec![255; 200 * 200];
        cache.draw_xps_glyphs(
            &mut transformed,
            200,
            &font,
            42.0,
            0,
            u8::MAX,
            20.0,
            0.84,
            [0.8, 0.6, -0.6, 0.8],
            std::iter::once((glyph, 100.0, 120.0)),
        );
        assert!(transformed.iter().any(|pixel| *pixel < 255));
    }

    #[test]
    fn fixed_xps_glyph_color_and_opacity_blend_into_grayscale_pages() {
        let bytes = std::fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let font = FontData::new(parley::fontique::Blob::new(Arc::new(bytes)), 0);
        let face = FontRef::from_index(font.data.data(), font.index).unwrap();
        let glyph = face.charmap().map('A').unwrap().to_u32();
        let mut cache = GlyphCache::with_hinting(true, FontHinting::Off, Arc::default());
        let mut opaque = vec![255; 200 * 200];
        cache.draw_xps_glyphs(
            &mut opaque,
            200,
            &font,
            48.0,
            64,
            u8::MAX,
            0.0,
            0.0,
            [1.0, 0.0, 0.0, 1.0],
            std::iter::once((glyph, 24.0, 88.0)),
        );
        let mut translucent = vec![255; 200 * 200];
        cache.draw_xps_glyphs(
            &mut translucent,
            200,
            &font,
            48.0,
            64,
            128,
            0.0,
            0.0,
            [1.0, 0.0, 0.0, 1.0],
            std::iter::once((glyph, 24.0, 88.0)),
        );
        assert!(opaque.iter().any(|&pixel| pixel < 255));
        assert!(translucent.iter().zip(&opaque).all(|(a, b)| a >= b));
        assert!(
            translucent
                .iter()
                .zip(&opaque)
                .any(|(a, b)| a > b && *a < 255)
        );
    }

    #[test]
    fn excessive_axes_are_explicit_logical_paint_failures_and_legacy_stays_unchanged() {
        let bytes = std::fs::read(crate::test_fixture("fonts/NotoSans-Regular.ttf")).unwrap();
        let font = FontData::new(parley::fontique::Blob::new(Arc::new(bytes)), 0);
        for logical in [false, true] {
            let mut cache = GlyphCache::with_hinting(logical, FontHinting::Off, Arc::default());
            let style = GlyphStyle {
                font: &font,
                size: 42.,
                variations: vec![0; MAX_AXES + 1],
                skew: 0.,
                clockwise: false,
                strength: 0.,
                transform: [1., 0., 0., 1.],
            };
            let mut frame = vec![255; 500 * 500];
            cache.begin_paint();
            cache.draw_positioned(
                &mut frame,
                500,
                &(0..500),
                style,
                std::iter::once((1, 0., 340.)),
                Ink {
                    gray: 0,
                    opacity: u8::MAX,
                    contrast: false,
                    gamma: crate::font_render::gamma_table(crate::font_render::NORMAL_GAMMA),
                },
            );
            assert_eq!(cache.check_paint().is_err(), logical);
            assert!(frame.iter().all(|&n| n == 255));
            assert_eq!(cache.bytes, 0);
        }
    }
}
