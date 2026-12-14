//! Tests for the shared text primitive ([`obc_render::text`]): glyph coverage, metrics, the ink
//! bounds and the rotated run, drawn into an in-memory `DrawTarget`.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use obc_render::text::{draw_text, draw_text_ccw, text_width, Font, TextAlign};

use crate::common::Buf;

const RED: Rgb888 = Rgb888::new(255, 0, 0);

#[test]
fn compact_ccw_text_grows_up_from_its_anchor() {
    let mut b = Buf::new(32, 48);
    let anchor = Point::new(4, 44);
    draw_text_ccw(&mut b, "AB", anchor, Font::Label, 2, RED);
    let (min_x, min_y, max_x, max_y) = b.bbox(RED).expect("rotated label should draw");
    assert!(min_x >= anchor.x && max_x < anchor.x + 12, "half-size Label is at most 12 px wide");
    assert!(min_y >= anchor.y - 12 && max_y < anchor.y, "two 6 px cells grow upward from the anchor");
}

#[test]
fn drawn_extent_fits_text_width() {
    // `text_width` is exact for the mono stand-in: the drawn ink never spills past
    // the advertised width, and the width scales linearly with the glyph count.
    let s = "MENU";
    let mut b = Buf::new(128, 16);
    draw_text(&mut b, s, Point::new(0, 0), Font::Label, TextAlign::Left, RED);
    let (_, _, maxx, _) = b.bbox(RED).expect("text should draw");
    assert!((maxx as u32) < text_width(s, Font::Label));
    assert_eq!(text_width("MMMM", Font::Label), 4 * Font::Label.char_width());
    assert!(text_width("MM", Font::Label) > text_width("M", Font::Label));
}

/// Latin-1 and Latin Extended-A coverage, for European route, ride and POI names. The text tiers
/// ship the extended glyph set; only the digits-only `Huge` clock tier stays ASCII. The assertion
/// is on glyph identity: the painted pixels for a char, relative to the cell, so "renders as a
/// real glyph, not the `?` fallback" is a concrete pixel comparison.
mod latin {
    use super::*;

    /// Painted (`RED`) pixels of a single-char string in `font`, as sorted cell-relative coords.
    fn glyph(s: &str, font: Font) -> Vec<(i32, i32)> {
        let mut b = Buf::new(40, 72); // fits the tallest text cell (Display 16×32) with margin
        draw_text(&mut b, s, Point::new(2, 2), font, TextAlign::Left, RED);
        let mut px: Vec<(i32, i32)> =
            (0..b.h).flat_map(|y| (0..b.w).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y) == RED).collect();
        px.sort_unstable();
        px
    }

    #[test]
    fn umlauts_and_accents_render_as_their_own_glyphs() {
        // Every umlaut/accent named in the issue draws a glyph distinct from the `?` fallback and
        // from its bare ASCII base — i.e. the diacritic is really there, in every text tier.
        let fallback = glyph("?", Font::Body);
        for font in [Font::Caption, Font::Label, Font::Body, Font::Display] {
            for (accented, base) in [("ä", "a"), ("ö", "o"), ("ü", "u"), ("é", "e"), ("è", "e"), ("à", "a")] {
                let g = glyph(accented, font);
                assert!(!g.is_empty(), "{accented} in {font:?} drew nothing");
                assert_ne!(g, glyph("?", font), "{accented} in {font:?} rendered as the '?' fallback");
                assert_ne!(g, glyph(base, font), "{accented} in {font:?} looks identical to '{base}'");
            }
        }
        // ß has no ASCII base but must still be its own glyph, not '?'.
        assert_ne!(glyph("ß", Font::Body), fallback, "ß rendered as '?'");
    }

    #[test]
    fn latin_extended_a_is_covered() {
        // Beyond Latin-1: Czech/Polish/Hungarian diacritics common in Central-European place names.
        for c in ["č", "š", "ž", "ł", "ő", "ű"] {
            assert_ne!(glyph(c, Font::Body), glyph("?", Font::Body), "{c} rendered as the '?' fallback");
        }
    }

    #[test]
    fn unmapped_chars_still_fall_back_to_question_mark() {
        // The mapping only reaches Latin Extended-A; anything past it (€, an emoji, CJK) must still
        // land on the '?' replacement glyph rather than a wrong slot or a panic.
        let fallback = glyph("?", Font::Body);
        for c in ["€", "→", "中", "🚲"] {
            assert_eq!(glyph(c, Font::Body), fallback, "{c} should fall back to '?'");
        }
    }
}

#[test]
fn capital_and_digit_metrics_match_raster_ink_and_cell_top() {
    for font in [Font::Caption, Font::Label, Font::Body, Font::Display, Font::Huge] {
        for text in ["H", "0123456789"] {
            let mut buf = Buf::new(340, 80);
            let anchor = Point::new(3, 5);
            draw_text(&mut buf, text, anchor, font, TextAlign::Left, RED);
            let (_, top, _, bottom) = buf.bbox(RED).unwrap();
            assert_eq!(top - anchor.y, font.cap_top() as i32, "{font:?}: {text}");
            assert_eq!(bottom + 1 - anchor.y, font.cap_bottom() as i32, "{font:?}: {text}");
            assert_eq!(bottom + 1 - top, font.cap_height() as i32, "{font:?}: {text}");
        }
    }
}

#[test]
fn vertically_centered_capitals_have_even_visible_padding() {
    use obc_render::{Canvas, Surface};
    for font in [Font::Caption, Font::Label, Font::Body, Font::Display, Font::Huge] {
        for height in [70, 71] {
            let mut buf = Buf::new(100, 90);
            Canvas::new(&mut buf, &|_| RED).text_vcentered("H0", 5, (7, height), font, TextAlign::Left, 0);
            let (_, top, _, bottom) = buf.bbox(RED).unwrap();
            let above = top - 7;
            let below = 7 + height - 1 - bottom;
            assert!((above - below).abs() <= 1, "{font:?}: {above} above, {below} below");
        }
    }
}

#[test]
fn ink_bounds_include_accents_descenders_and_fallback_glyphs() {
    use obc_render::text::text_ink_bounds;
    for font in [Font::Caption, Font::Label, Font::Body, Font::Display] {
        for text in ["Q", "FERMÉ", "Drücken", "Appuyer", "gjpqy", "🚲"] {
            let mut buf = Buf::new(180, 50);
            draw_text(&mut buf, text, Point::zero(), font, TextAlign::Left, RED);
            let (_, top, _, bottom) = buf.bbox(RED).unwrap();
            assert_eq!(text_ink_bounds(text, font), Some(top..bottom + 1), "{font:?}: {text}");
        }
        assert_eq!(text_ink_bounds("", font), None);
        assert_eq!(text_ink_bounds("   ", font), None);
    }
}
