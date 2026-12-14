//! Detect a dominant text baseline in a bounded, upright preview of a scanned page.
//! The correction is a display transform. Saved rectangles and OCR remain in source space.

use std::collections::HashMap;
use std::ops::Range;

use hayro::kurbo::{Affine, Point, Rect};

use crate::Result;
use crate::fixed::RenderRequest;
use crate::fixed_text::PdfTextRect;

const PREVIEW_SIDE: f32 = 400.0;
const MAX_STRAIGHTEN_DEGREES: usize = 25;
const ANGLE_STEPS_PER_DEGREE: usize = 20;
const ANGLE_COUNT: usize = MAX_STRAIGHTEN_DEGREES * ANGLE_STEPS_PER_DEGREE * 2 + 1;
const ANGLE_ZERO: usize = MAX_STRAIGHTEN_DEGREES * ANGLE_STEPS_PER_DEGREE;

#[derive(Default)]
pub(crate) struct DeskewCache {
    // One small entry per visited page, bounded by the document provider's page limit.
    angles: HashMap<usize, [f32; MAX_STRAIGHTEN_DEGREES + 1]>,
}

impl DeskewCache {
    #[cfg(test)]
    pub(crate) fn angles_count(&self) -> usize {
        self.angles.len()
    }

    pub(crate) fn correction(
        &mut self,
        page: usize,
        size: (f32, f32),
        limit: u8,
        crop: Option<PdfTextRect>,
        render: impl FnOnce(RenderRequest) -> Result<Vec<u8>>,
    ) -> Result<Affine> {
        if limit == 0 {
            return Ok(Affine::IDENTITY);
        }
        let angle = match self.angles.entry(page) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                entry.get()[usize::from(limit.min(MAX_STRAIGHTEN_DEGREES as u8))]
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                let scale = PREVIEW_SIDE / size.0.max(size.1);
                let width = (size.0 * scale).round().max(1.0) as u32;
                let height = (size.1 * scale).round().max(1.0) as u32;
                let pixels = render(RenderRequest {
                    width,
                    height,
                    scale,
                    x: 0.0,
                    y: 0.0,
                    turns: 0,
                })?;
                let estimates = estimate_for_limits(&pixels, width as usize, height as usize);
                let angle = estimates[usize::from(limit.min(MAX_STRAIGHTEN_DEGREES as u8))];
                entry.insert(estimates);
                angle
            }
        };
        if angle == 0.0 {
            return Ok(Affine::IDENTITY);
        }
        let bounds = source_rect(size, crop.unwrap_or(FULL_PAGE));
        let center = bounds.center().to_vec2();
        let rotate = Affine::rotate(f64::from(-angle).to_radians());
        let rotated = rotate.transform_rect_bbox(bounds);
        // Keep all four corners of the chosen page/crop inside the existing fit or scroll slot.
        let fit = (bounds.width() / rotated.width()).min(bounds.height() / rotated.height());
        Ok(Affine::translate(center) * Affine::scale(fit) * rotate * Affine::translate(-center))
    }
}

fn estimate_for_limits(
    pixels: &[u8],
    width: usize,
    height: usize,
) -> [f32; MAX_STRAIGHTEN_DEGREES + 1] {
    let mut estimates = [0.0; MAX_STRAIGHTEN_DEGREES + 1];
    if width < 40 || height < 40 || pixels.len() != width * height {
        return estimates;
    }
    // Ignore the outside margins so a scanner bed or binding cannot dominate the score.
    let pad_x = (width / 24).max(1);
    let pad_y = (height / 24).max(1);
    // Use the page's upper-quartile tone as paper, then count ink relative to it.
    // This keeps faint scans usable without allowing the paper grain into the baseline score.
    let mut tones = [0_u32; 256];
    let mut sample_count = 0_u32;
    for y in pad_y..height - pad_y {
        for x in pad_x..width - pad_x {
            tones[usize::from(pixels[y * width + x])] += 1;
            sample_count += 1;
        }
    }
    let target = sample_count.saturating_mul(3) / 4;
    let mut accumulated = 0_u32;
    let paper = tones
        .iter()
        .position(|amount| {
            accumulated += *amount;
            accumulated >= target
        })
        .unwrap_or(255) as u8;
    if paper < 20 {
        return estimates;
    }
    let ink_threshold = paper.saturating_sub(12);
    let ink_count = (pad_y..height - pad_y)
        .flat_map(|y| (pad_x..width - pad_x).map(move |x| pixels[y * width + x]))
        .filter(|&tone| tone <= ink_threshold)
        .count();
    if ink_count < 100 {
        return estimates;
    }

    // Build a bounded 0.05° profile once per page. For each trial angle, shear
    // sample rows through the raster and score how strongly ink concentrates
    // into horizontal baselines. This mirrors the observable stock method
    // without importing its implementation.
    let mut scores = [0.0_f32; ANGLE_COUNT];
    for (index, score) in scores.iter_mut().enumerate() {
        let angle = (index as f32 - ANGLE_ZERO as f32) / ANGLE_STEPS_PER_DEGREE as f32;
        *score = row_density_score(pixels, width, height, pad_x, pad_y, ink_threshold, angle);
    }

    let mut refined_peaks = HashMap::new();
    for limit in 1..=MAX_STRAIGHTEN_DEGREES {
        estimates[limit] = best_within_limit(
            &scores,
            pixels,
            width,
            height,
            pad_x,
            pad_y,
            ink_threshold,
            limit,
            &mut refined_peaks,
        );
    }
    estimates
}

fn row_density_score(
    pixels: &[u8],
    width: usize,
    height: usize,
    pad_x: usize,
    pad_y: usize,
    ink_threshold: u8,
    angle: f32,
) -> f32 {
    let center_x = width as f32 * 0.5;
    let max_shift = (angle.to_radians().tan().abs() * (center_x - pad_x as f32)).ceil() as isize;
    let first_row = (pad_y as isize + max_shift).max(0) as usize;
    let end_row = height
        .saturating_sub(pad_y)
        .saturating_sub(max_shift.max(0) as usize);
    if first_row >= end_row || end_row - first_row < 8 {
        return 0.0;
    }

    let slope = angle.to_radians().tan();
    let mut sum = 0.0_f64;
    let mut square_sum = 0.0_f64;
    let mut rows = 0_u32;
    for row in first_row..end_row {
        let mut ink = 0_u32;
        let mut columns = 0_u32;
        for x in pad_x..width - pad_x {
            let offset = (row as f32 + slope * (x as f32 - center_x)).round() as isize;
            if offset < 0 || offset >= height as isize {
                continue;
            }
            columns += 1;
            if pixels[offset as usize * width + x] < ink_threshold {
                ink += 1;
            }
        }
        if columns == 0 {
            continue;
        }
        let percent = f64::from(ink) / f64::from(columns);
        sum += percent;
        square_sum += percent * percent;
        rows += 1;
    }
    if rows == 0 {
        return 0.0;
    }
    let mean = sum / f64::from(rows);
    (square_sum / f64::from(rows) - mean * mean).max(0.0).sqrt() as f32
}

fn best_within_limit(
    scores: &[f32; ANGLE_COUNT],
    pixels: &[u8],
    width: usize,
    height: usize,
    pad_x: usize,
    pad_y: usize,
    ink_threshold: u8,
    limit: usize,
    refined_peaks: &mut HashMap<usize, f32>,
) -> f32 {
    let radius = limit * ANGLE_STEPS_PER_DEGREE;
    let start = ANGLE_ZERO - radius;
    let end = ANGLE_ZERO + radius;
    let Some((best_index, &best_score)) = scores[start..=end]
        .iter()
        .enumerate()
        .max_by(|left, right| left.1.total_cmp(right.1))
    else {
        return 0.0;
    };
    let best_index = start + best_index;
    let min_score = scores[start..=end]
        .iter()
        .copied()
        .fold(f32::INFINITY, f32::min);
    if best_score <= f32::EPSILON || min_score / best_score > 0.95 {
        return 0.0;
    }

    let angle = (best_index as f32 - ANGLE_ZERO as f32) / ANGLE_STEPS_PER_DEGREE as f32;
    // If the best result is pinned to the chosen limit, the page may be more
    // tilted than the user allowed. Leave it alone, as the stock control does.
    if angle.abs() <= 0.5 || (limit as f32 - angle.abs()).abs() < 0.25 {
        return 0.0;
    }

    let left = best_index.saturating_sub(1).max(start);
    let right = (best_index + 1).min(end);
    let is_peak = best_index > start
        && best_index < end
        && scores[best_index] >= scores[left]
        && scores[best_index] >= scores[right];
    let peak_count = (start + 1..end)
        .filter(|&index| {
            scores[index] >= best_score * 0.95
                && scores[index] >= scores[index - 1]
                && scores[index] >= scores[index + 1]
        })
        .count();
    if !is_peak || peak_count != 1 {
        return angle;
    }
    if let Some(&refined) = refined_peaks.get(&best_index) {
        return refined;
    }

    // Refine a single clear peak to 0.01° while staying inside the selected limit.
    let mut refined = (best_score, angle);
    for step in -4..=4 {
        let candidate = angle + step as f32 * 0.01;
        if candidate.abs() > limit as f32 {
            continue;
        }
        let score = row_density_score(
            pixels,
            width,
            height,
            pad_x,
            pad_y,
            ink_threshold,
            candidate,
        );
        if score > refined.0 {
            refined = (score, candidate);
        }
    }
    refined_peaks.insert(best_index, refined.1);
    refined.1
}

pub(crate) const FULL_PAGE: PdfTextRect = PdfTextRect {
    x0: 0.0,
    y0: 0.0,
    x1: 1.0,
    y1: 1.0,
};

pub(crate) fn source_rect(size: (f32, f32), r: PdfTextRect) -> Rect {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    Rect::new(
        f64::from(r.x0) * w,
        f64::from(r.y0) * h,
        f64::from(r.x1) * w,
        f64::from(r.y1) * h,
    )
}

/// Four projected source corners. Raster masks and highlights use the polygon, never its
/// axis-aligned bounding box, which can include neighboring words on a tilted page.
pub(crate) struct Quad([Point; 4]);

impl Quad {
    pub(crate) fn project(rect: Rect, transform: Affine) -> Self {
        Self([
            transform * Point::new(rect.x0, rect.y0),
            transform * Point::new(rect.x1, rect.y0),
            transform * Point::new(rect.x1, rect.y1),
            transform * Point::new(rect.x0, rect.y1),
        ])
    }

    pub(crate) fn bounds(&self) -> Rect {
        self.0
            .iter()
            .fold(Rect::from_points(self.0[0], self.0[0]), |r, &p| {
                r.union_pt(p)
            })
    }

    pub(crate) fn row(&self, y: usize, width: usize) -> Range<usize> {
        let scan = y as f64 + 0.5;
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        for (a, b) in self.0.iter().zip(self.0.iter().cycle().skip(1)) {
            if a.y.min(b.y) <= scan && scan < a.y.max(b.y) {
                let x = a.x + (scan - a.y) / (b.y - a.y) * (b.x - a.x);
                left = left.min(x);
                right = right.max(x);
            }
        }
        if left >= right {
            return 0..0;
        }
        let pixel = |x: f64| ((x - 0.5).ceil() as usize).min(width);
        pixel(left)..pixel(right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(angle: f32) -> Vec<u8> {
        let mut page = vec![247; 320 * 360];
        let slope = angle.to_radians().tan();
        for top in (62..285).step_by(18) {
            for x in 24..296 {
                if x % 39 > 30 || x % 7 > 4 {
                    continue;
                }
                let y = top + (((x - 160) as f32) * slope).round() as i32;
                for dy in 0..4 {
                    page[((y + dy) * 320 + x) as usize] = 30;
                }
            }
        }
        page
    }

    #[test]
    fn detects_both_slopes_and_leaves_blank_or_upright_scans_alone() {
        for actual in [-14.25, -5.0, 0.0, 3.5, 24.0] {
            assert!((estimate_for_limits(&sample(actual), 320, 360)[25] - actual).abs() <= 0.5);
        }
        assert!(
            estimate_for_limits(&vec![196; 320 * 360], 320, 360)
                .iter()
                .all(|angle| *angle == 0.0)
        );
    }

    #[test]
    fn each_straighten_limit_uses_a_candidate_inside_its_selected_range() {
        let estimates = estimate_for_limits(&sample(8.0), 320, 360);
        for limit in 1..=MAX_STRAIGHTEN_DEGREES {
            assert!(estimates[limit].abs() <= limit as f32);
        }
        assert!((estimates[10] - 8.0).abs() <= 0.5);
    }

    #[test]
    fn upright_page_scores_do_not_invent_a_small_rotation() {
        let estimates = estimate_for_limits(&sample(0.0), 320, 360);
        assert!(estimates.iter().all(|angle| *angle == 0.0));
    }
}
