//! KOReader's corner state icons (`frontend/apps/reader/modules/readerflipping.lua`): a small mark in the top-left
//! corner while page flipping (an open book) or bookmark flipping (a bookmark) is on, while a text hold has passed
//! the very long press interval (a clock), and while page numbers are counted in the background (an hourglass). Like the dog-ear, Reader paints
//! it into the page raster, because the page picture is composited over vector drawing.
use primitive_ui::{GrayImage, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CornerIcon {
    PageFlipping,
    BookmarkFlipping,
    VeryLongPress,
    Rendering,
}

/// The icon's place on screen, as KOReader keeps it in the top-left corner.
pub(crate) const PLACE: Rect = Rect {
    x: 12,
    y: 12,
    w: 32,
    h: 32,
};

/// Paint `icon` into `page`, a picture drawn at `picture` on screen.
pub(crate) fn paint(page: &mut GrayImage, picture: Rect, icon: CornerIcon) {
    let (left, top) = (PLACE.x - picture.x, PLACE.y - picture.y);
    let mut ink = |x: i32, y: i32| {
        let (px, py) = (left + x, top + y);
        if px >= 0 && py >= 0 && (px as u32) < page.width && (py as u32) < page.height {
            page.pixels[py as usize * page.width as usize + px as usize] = 0;
        }
    };
    match icon {
        CornerIcon::PageFlipping => {
            // Two facing pages: outlined rectangles either side of a spine.
            for (x0, x1) in [(2, 15), (17, 30)] {
                for x in x0..=x1 {
                    for y in [6, 7, 25, 26] {
                        ink(x, y);
                    }
                }
                for y in 6..=26 {
                    for x in [x0, x0 + 1, x1 - 1, x1] {
                        ink(x, y);
                    }
                }
            }
        }
        CornerIcon::VeryLongPress => {
            // A clock face with two hands.
            for y in 0..32_i32 {
                for x in 0..32_i32 {
                    let d = (x - 16).pow(2) + (y - 16).pow(2);
                    if (144..=196).contains(&d) {
                        ink(x, y);
                    }
                }
            }
            for y in 7..=16 {
                ink(15, y);
                ink(16, y);
            }
            for x in 16..=23 {
                ink(x, 15);
                ink(x, 16);
            }
        }
        CornerIcon::Rendering => {
            // An hourglass: two triangles between two bars.
            for x in 6..=26 {
                for y in [3, 4, 27, 28] {
                    ink(x, y);
                }
            }
            for y in 5..=26_i32 {
                let half = (y - 16).abs() * 9 / 11;
                for x in 16 - half..=16 + half {
                    ink(x, y);
                }
            }
        }
        CornerIcon::BookmarkFlipping => {
            // A ribbon with a notch at its foot.
            for y in 2..=29_i32 {
                for x in 9..=23_i32 {
                    let notch = y > 20 && (x - 16).abs() < y - 20;
                    if !notch {
                        ink(x, y);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> GrayImage {
        GrayImage {
            width: 100,
            height: 100,
            pixels: vec![255; 100 * 100],
        }
    }

    #[test]
    fn icons_mark_the_top_left_corner_of_the_page() {
        for icon in [
            CornerIcon::PageFlipping,
            CornerIcon::BookmarkFlipping,
            CornerIcon::VeryLongPress,
            CornerIcon::Rendering,
        ] {
            let mut page = blank();
            paint(&mut page, Rect::new(0, 0, 100, 100), icon);
            let dark = |x: usize, y: usize| page.pixels[y * 100 + x] == 0;
            assert!((12..44).any(|y| (12..44).any(|x| dark(x, y))), "{icon:?}");
            assert!(!(44..100).any(|y| (0..100).any(|x| dark(x, y))), "{icon:?}");
        }
    }

    #[test]
    fn a_picture_placed_lower_is_offset_and_clipped() {
        let mut page = blank();
        paint(
            &mut page,
            Rect::new(0, 30, 100, 100),
            CornerIcon::BookmarkFlipping,
        );
        // Rows above the picture's top are outside it.
        assert!(page.pixels[..100].iter().any(|pixel| *pixel == 0));
    }
}
