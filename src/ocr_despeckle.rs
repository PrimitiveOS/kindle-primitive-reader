//! Remove isolated specks from a grayscale OCR raster before recognition.
//!
//! A dark connected component (value below 128) whose bounding box is at most
//! `MAX_SPECK_SIDE` pixels on each side is painted white. This approximates KOReader's
//! reflow speckle ignore at its stock size (defect size 1.0). On a rendered text page
//! with 260 random 1–3 px specks, OCR without this step lost 14 words and added 13
//! (including junk such as `22222?` and a `.` box from a speck); with it, the word
//! list differs from the clean page by 2 lost and 2 added.

/// Largest bounding-box side, in pixels, that counts as a speck.
pub(crate) const MAX_SPECK_SIDE: usize = 3;

/// Paint dark specks white and return how many components were removed.
///
/// `pixels` holds `width * height` grayscale bytes. A buffer of any other length is left
/// unchanged.
pub(crate) fn remove_specks(pixels: &mut [u8], width: u32, height: u32) -> usize {
    let (width, height) = (width as usize, height as usize);
    if width == 0 || height == 0 || pixels.len() != width * height {
        return 0;
    }
    let mut seen = vec![false; pixels.len()];
    let mut stack = Vec::new();
    let mut members = Vec::new();
    let mut removed = 0;
    for start in 0..pixels.len() {
        if seen[start] || pixels[start] >= 128 {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        members.clear();
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (usize::MAX, 0, usize::MAX, 0);
        while let Some(index) = stack.pop() {
            members.push(index);
            let (x, y) = (index % width, index / width);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = ny * width + nx;
                    if !seen[next] && pixels[next] < 128 {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
        }
        if max_x - min_x < MAX_SPECK_SIDE && max_y - min_y < MAX_SPECK_SIDE {
            for &index in &members {
                pixels[index] = 255;
            }
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(width: usize, height: usize) -> Vec<u8> {
        vec![255; width * height]
    }

    fn paint(pixels: &mut [u8], width: usize, x: usize, y: usize, w: usize, h: usize) {
        for row in y..y + h {
            for col in x..x + w {
                pixels[row * width + col] = 0;
            }
        }
    }

    #[test]
    fn removes_isolated_specks_and_keeps_strokes_and_blocks() {
        let (width, height) = (40, 40);
        let mut pixels = page(width, height);
        paint(&mut pixels, width, 2, 2, 1, 1); // single pixel
        paint(&mut pixels, width, 6, 2, 3, 3); // 3 x 3 speck
        paint(&mut pixels, width, 2, 20, 4, 4); // 4 x 4 block, kept
        paint(&mut pixels, width, 12, 10, 20, 2); // 2 px thick stroke, 20 px long, kept
        let removed = remove_specks(&mut pixels, width as u32, height as u32);
        assert_eq!(removed, 2);
        assert_eq!(pixels[2 * width + 2], 255);
        assert_eq!(pixels[2 * width + 6], 255);
        assert_eq!(pixels[20 * width + 2], 0);
        assert_eq!(pixels[10 * width + 12], 0);
    }

    #[test]
    fn touching_specks_form_one_component_and_a_mismatched_buffer_is_untouched() {
        let (width, height) = (20, 20);
        let mut pixels = page(width, height);
        paint(&mut pixels, width, 4, 4, 2, 2);
        paint(&mut pixels, width, 6, 4, 2, 2); // touches the first: 4 px wide, kept
        assert_eq!(remove_specks(&mut pixels, width as u32, height as u32), 0);
        let mut short = vec![0u8; 5];
        assert_eq!(remove_specks(&mut short, width as u32, height as u32), 0);
        assert_eq!(short, vec![0u8; 5]);
    }
}
