// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use skrifa::{
    FontRef, MetadataProvider,
    instance::{Location, Size},
};

pub(super) const FONT_METRIC_EM_SIZE: f32 = 1000.0;

fn positive_font_metric(height: Option<f32>) -> Option<f32> {
    height.filter(|height| height.is_finite() && *height > 0.0)
}

pub(super) fn adjusted_font_x_height(
    glyph_x_height: Option<f32>,
    os2_x_height: Option<f32>,
) -> f32 {
    positive_font_metric(glyph_x_height)
        .or_else(|| positive_font_metric(os2_x_height))
        // Match CREngine's final fallback when neither the lowercase x outline
        // nor OS/2.sxHeight supplies a positive value.
        .unwrap_or(FONT_METRIC_EM_SIZE * 0.5)
}

pub(super) fn lowercase_x_glyph_height(face: &FontRef<'_>, location: &Location) -> Option<f32> {
    let glyph = face.charmap().map('x')?;
    face.glyph_metrics(Size::new(FONT_METRIC_EM_SIZE), location)
        .bounds(glyph)
        .map(|bounds| bounds.y_max)
}

#[cfg(test)]
mod tests {
    use super::{
        FONT_METRIC_EM_SIZE, adjusted_font_x_height, lowercase_x_glyph_height, positive_font_metric,
    };
    use skrifa::{FontRef, MetadataProvider, instance::Size, metrics::Metrics};

    #[test]
    fn actual_lowercase_x_outline_takes_precedence_over_os2_x_height() {
        let bytes = include_bytes!("../../../../tests/fixtures/fonts/NotoSans-Regular.ttf");
        let face = FontRef::new(bytes.as_slice()).unwrap();
        let location = face.axes().location(std::iter::empty::<(&str, f32)>());
        let os2 = Metrics::new(&face, Size::new(FONT_METRIC_EM_SIZE), &location).x_height;
        let glyph = lowercase_x_glyph_height(&face, &location).expect("Noto Sans has lowercase x");

        assert!(glyph.is_finite() && glyph > 0.0);
        assert_eq!(adjusted_font_x_height(Some(glyph), os2), glyph);
    }

    #[test]
    fn a_missing_lowercase_x_uses_os2_x_height_when_available() {
        let bytes = include_bytes!("../../../../tests/fixtures/fonts/NotoSansArabic-Regular.ttf");
        let face = FontRef::new(bytes.as_slice()).unwrap();
        let location = face.axes().location(std::iter::empty::<(&str, f32)>());
        assert!(lowercase_x_glyph_height(&face, &location).is_none());
        let os2 = Metrics::new(&face, Size::new(FONT_METRIC_EM_SIZE), &location).x_height;
        let expected = positive_font_metric(os2).unwrap_or(FONT_METRIC_EM_SIZE * 0.5);

        assert_eq!(adjusted_font_x_height(None, os2), expected);
    }

    #[test]
    fn unusable_outline_and_os2_metrics_fall_back_to_half_an_em() {
        for (glyph, os2) in [
            (None, None),
            (Some(0.0), Some(0.0)),
            (Some(f32::NAN), Some(f32::INFINITY)),
            (Some(-1.0), Some(-1.0)),
        ] {
            assert_eq!(
                adjusted_font_x_height(glyph, os2),
                FONT_METRIC_EM_SIZE * 0.5
            );
        }
    }

    #[test]
    fn os2_x_height_is_the_second_choice_after_an_unusable_glyph_box() {
        assert_eq!(adjusted_font_x_height(Some(0.0), Some(430.0)), 430.0);
        assert_eq!(adjusted_font_x_height(None, Some(430.0)), 430.0);
    }
}
