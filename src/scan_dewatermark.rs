//! Bounded automatic paper cleanup for fixed-page scans.
//!
//! KOReader delegates its Dewatermark option to k2pdfopt's page optimizer. This
//! module is an independent native approximation: it estimates local
//! between-class grayscale thresholds and blends them across the page. It never
//! modifies the source page or its coordinate geometry.

const MAX_SAMPLES: usize = 1_000_000;
const TILE_SIZE: usize = 128;
const MAX_SAMPLES_PER_TILE: usize = 4_096;
const MAX_GRID_CELLS: usize = 65_536;
const MAX_ADAPTIVE_DELTA: u8 = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ThresholdMap {
    width: usize,
    height: usize,
    columns: usize,
    rows: usize,
    thresholds: Vec<u8>,
}

impl ThresholdMap {
    pub(crate) fn at(&self, x: usize, y: usize) -> u8 {
        if self.thresholds.len() == 1 {
            return self.thresholds[0];
        }
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        const FRACTION: u64 = 1 << 16;
        let (x0, x1, fx) = tile_axis(x, self.columns);
        let (y0, y1, fy) = tile_axis(y, self.rows);
        let inverse_x = FRACTION - fx;
        let inverse_y = FRACTION - fy;
        let get =
            |column: usize, row: usize| u64::from(self.thresholds[row * self.columns + column]);
        let upper = get(x0, y0) * inverse_x + get(x1, y0) * fx;
        let lower = get(x0, y1) * inverse_x + get(x1, y1) * fx;
        let blended = upper * inverse_y + lower * fy;
        let denominator = FRACTION * FRACTION;
        ((blended + denominator / 2) / denominator).min(255) as u8
    }
}

/// Return neighboring tile indices and a 16-bit fractional coordinate. Tile
/// thresholds are centered on their 128-pixel sample regions, with edge
/// coordinates clamped to the nearest available tile.
fn tile_axis(pixel: usize, cells: usize) -> (usize, usize, u64) {
    const FRACTION: u64 = 1 << 16;
    let pixel = pixel as u64;
    let coordinate = if pixel < (TILE_SIZE / 2) as u64 {
        0
    } else {
        pixel
            .saturating_sub((TILE_SIZE / 2) as u64)
            .saturating_mul(2)
            .saturating_add(1)
            .saturating_mul(FRACTION / (TILE_SIZE as u64 * 2))
    };
    let maximum = (cells.saturating_sub(1) as u64).saturating_mul(FRACTION);
    let coordinate = coordinate.min(maximum);
    let first = (coordinate / FRACTION) as usize;
    let second = (first + 1).min(cells.saturating_sub(1));
    let fraction = coordinate % FRACTION;
    (first, second, fraction)
}

/// Return an Otsu-style threshold for a grayscale page, after an optional
/// display tone mapping. A uniform page has no useful split and returns None.
pub(crate) fn threshold(pixels: &[u8], tone_map: Option<&[u8; 256]>) -> Option<u8> {
    if pixels.len() < 2 {
        return None;
    }
    let stride = pixels.len().div_ceil(MAX_SAMPLES).max(1);
    let mut histogram = [0_u64; 256];
    let mut count = 0_u64;
    let mut total = 0_u64;
    for &pixel in pixels.iter().step_by(stride) {
        let tone = tone_map.map_or(pixel, |map| map[usize::from(pixel)]);
        histogram[usize::from(tone)] += 1;
        count += 1;
        total += u64::from(tone);
    }
    threshold_histogram(&histogram, count, total)
}

/// Estimate one bounded local threshold per 128-pixel tile, then smooth the
/// field so adjacent tiles do not create visible seams. Flat tiles use the
/// page threshold and local estimates cannot move more than 24 gray levels
/// from it. The final map is sampled by display code with bilinear blending.
pub(crate) fn adaptive_thresholds(
    pixels: &[u8],
    width: usize,
    height: usize,
    tone_map: Option<&[u8; 256]>,
) -> Option<ThresholdMap> {
    let pixel_count = width.checked_mul(height)?;
    if width == 0 || height == 0 || pixel_count != pixels.len() {
        return None;
    }
    let global = threshold(pixels, tone_map)?;
    let columns = width.div_ceil(TILE_SIZE);
    let rows = height.div_ceil(TILE_SIZE);
    let cells = columns.checked_mul(rows)?;
    if cells > MAX_GRID_CELLS {
        return Some(ThresholdMap {
            width,
            height,
            columns: 1,
            rows: 1,
            thresholds: vec![global],
        });
    }
    let per_tile_budget = (MAX_SAMPLES / cells.max(1)).clamp(16, MAX_SAMPLES_PER_TILE);
    let low = global.saturating_sub(MAX_ADAPTIVE_DELTA);
    let high = global.saturating_add(MAX_ADAPTIVE_DELTA);
    let mut thresholds = Vec::with_capacity(cells);
    for row in 0..rows {
        let top = row * TILE_SIZE;
        let bottom = (top + TILE_SIZE).min(height);
        for column in 0..columns {
            let left = column * TILE_SIZE;
            let right = (left + TILE_SIZE).min(width);
            let tile_width = right - left;
            let tile_height = bottom - top;
            let tile_area = tile_width.saturating_mul(tile_height);
            let stride = integer_sqrt_ceil(tile_area.div_ceil(per_tile_budget)).max(1);
            let mut histogram = [0_u64; 256];
            let mut count = 0_u64;
            let mut total = 0_u64;
            for y in (top..bottom).step_by(stride) {
                let start = y * width + left;
                for &pixel in pixels[start..start + tile_width].iter().step_by(stride) {
                    let tone = tone_map.map_or(pixel, |map| map[usize::from(pixel)]);
                    histogram[usize::from(tone)] += 1;
                    count += 1;
                    total += u64::from(tone);
                }
            }
            let local = threshold_histogram(&histogram, count, total).unwrap_or(global);
            thresholds.push(local.clamp(low, high));
        }
    }

    let original = thresholds.clone();
    for row in 0..rows {
        for column in 0..columns {
            let mut weighted_sum = 0_u32;
            let mut weight_sum = 0_u32;
            for dy in -1_i32..=1 {
                let Some(sample_row) = row
                    .checked_add_signed(dy as isize)
                    .filter(|&value| value < rows)
                else {
                    continue;
                };
                for dx in -1_i32..=1 {
                    let Some(sample_column) = column
                        .checked_add_signed(dx as isize)
                        .filter(|&value| value < columns)
                    else {
                        continue;
                    };
                    let weight =
                        (if dx == 0 { 2_u32 } else { 1 }) * (if dy == 0 { 2_u32 } else { 1 });
                    weighted_sum +=
                        u32::from(original[sample_row * columns + sample_column]) * weight;
                    weight_sum += weight;
                }
            }
            thresholds[row * columns + column] =
                ((weighted_sum + weight_sum / 2) / weight_sum) as u8;
        }
    }

    Some(ThresholdMap {
        width,
        height,
        columns,
        rows,
        thresholds,
    })
}

fn integer_sqrt_ceil(value: usize) -> usize {
    let mut root = (value as f64).sqrt() as usize;
    while root.saturating_mul(root) < value {
        root += 1;
    }
    root
}

fn threshold_histogram(histogram: &[u64; 256], count: u64, total: u64) -> Option<u8> {
    if count < 2 {
        return None;
    }
    let mut lower_count = 0_u64;
    let mut lower_sum = 0_u64;
    let mut best_score = -1.0_f64;
    let mut first_best = 0_u8;
    let mut last_best = 0_u8;
    for split in 0_u16..=254 {
        let tone = split as usize;
        lower_count += histogram[tone];
        lower_sum += histogram[tone] * u64::from(split as u8);
        let upper_count = count - lower_count;
        if lower_count == 0 || upper_count == 0 {
            continue;
        }
        let delta = (lower_sum * count) as f64 - (total * lower_count) as f64;
        let score = delta * delta / (lower_count as f64 * upper_count as f64);
        let tolerance = best_score.abs().max(1.0) * 1.0e-12;
        if score > best_score + tolerance {
            best_score = score;
            first_best = split as u8;
            last_best = split as u8;
        } else if (score - best_score).abs() <= tolerance {
            last_best = split as u8;
        }
    }
    (best_score >= 0.0).then(|| first_best + (last_best - first_best) / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_midpoint_between_ink_and_paper_modes() {
        let mut page = vec![28; 20_000];
        page.extend(vec![224; 80_000]);
        let threshold = threshold(&page, None).unwrap();
        assert!((28..224).contains(&threshold));
        assert_eq!(threshold, 125);
    }

    #[test]
    fn applies_the_display_tone_map_when_estimating_threshold() {
        let mut page = vec![20; 5_000];
        page.extend(vec![140; 15_000]);
        let mut tones = std::array::from_fn(|tone| tone as u8);
        tones[140] = 220;
        assert_eq!(threshold(&page, Some(&tones)), Some(119));
    }

    #[test]
    fn uniform_or_too_small_pages_have_no_automatic_threshold() {
        assert_eq!(threshold(&[255; 128], None), None);
        assert_eq!(threshold(&[0], None), None);
        assert!(adaptive_thresholds(&[255; 128], 16, 8, None).is_none());
    }

    #[test]
    fn spatially_varying_watermark_thresholds_change_smoothly_across_the_page() {
        let width = 256;
        let height = 128;
        let mut page = vec![232; width * height];
        for y in 0..height {
            for x in 0..width {
                if (x + y) % 7 == 0 {
                    page[y * width + x] = if x < width / 2 { 176 } else { 196 };
                }
                if (x * 3 + y * 5) % 53 == 0 {
                    page[y * width + x] = 48;
                }
            }
        }
        let map = adaptive_thresholds(&page, width, height, None).unwrap();
        assert_eq!(map.width, width);
        assert_eq!(map.height, height);
        assert!(map.at(127, 64).abs_diff(map.at(128, 64)) <= 1);
        assert!(map.at(64, 64).abs_diff(map.at(192, 64)) > 0);
        assert!(map.at(64, 64).abs_diff(threshold(&page, None).unwrap()) <= MAX_ADAPTIVE_DELTA);
    }

    #[test]
    fn adaptive_map_rejects_inconsistent_dimensions() {
        assert!(adaptive_thresholds(&[0; 4], 128, 128, None).is_none());
    }

    #[test]
    fn threshold_map_interpolates_between_tile_centers_and_clamps_edges() {
        let map = ThresholdMap {
            width: 256,
            height: 1,
            columns: 2,
            rows: 1,
            thresholds: vec![50, 100],
        };
        assert_eq!(map.at(0, 0), 50);
        assert_eq!(map.at(63, 0), 50);
        assert_eq!(map.at(127, 0), 75);
        assert_eq!(map.at(128, 0), 75);
        assert_eq!(map.at(255, 0), 100);
    }
}
