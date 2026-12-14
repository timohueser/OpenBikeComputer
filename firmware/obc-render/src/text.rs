//! On-screen text: the shared text primitive for the device UI.
//!
//! It wires the converted Terminus bitmap face in size tiers, so the font is a single edit here.
//! The colour is already resolved to the target's pixel type, so text quantizes to the 64-colour
//! panel exactly like the map does and stays true-colour in the simulator.

use embedded_graphics::{
    image::GetPixel, mono_font::MonoFont, pixelcolor::BinaryColor, prelude::*, primitives::Rectangle,
};

use crate::font_data;

/// A text size, one of five Terminus tiers. The names describe intent, not pixel sizes, so screen
/// code reads the same whichever Terminus cut each maps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    /// Terminus 10×20 (cap about 1.76 mm): annotation over other content, such as settlement names.
    Caption,
    /// Terminus 12×24 (cap ≈ 2.0 mm) — dense labels, list captions, the HUD strip title.
    Label,
    /// Terminus 14×28 (cap ≈ 2.44 mm) — list / menu rows and body text.
    Body,
    /// Terminus 16×32 (cap ≈ 2.71 mm) — glanceable numbers (speed, the big stat tiles).
    Display,
    /// Terminus 32×64 (cap about 5.4 mm): the one oversized readout, the Home-screen clock,
    /// pixel-doubled from `Display`.
    Huge,
}

impl Font {
    /// The backing Terminus [`MonoFont`]: the single point the typeface is chosen.
    #[inline]
    pub(crate) fn mono(self) -> &'static MonoFont<'static> {
        match self {
            Font::Caption => &font_data::TER_U20B,
            Font::Label => &font_data::TER_U24B,
            Font::Body => &font_data::TER_U28B,
            Font::Display => &font_data::TER_U32B,
            Font::Huge => &font_data::TER_U64B,
        }
    }

    /// The font's glyph strip, as [`font_data`] lays it out.
    #[inline]
    fn strip(self) -> &'static [u8] {
        match self {
            Font::Caption => font_data::STRIP_U20B,
            Font::Label => font_data::STRIP_U24B,
            Font::Body => font_data::STRIP_U28B,
            Font::Display => font_data::STRIP_U32B,
            Font::Huge => font_data::STRIP_U64B,
        }
    }

    /// Glyph cell width in pixels; the face is monospace.
    #[inline]
    pub fn char_width(self) -> u32 {
        self.mono().character_size.width
    }

    /// Glyph cell height in pixels, the per-row advance for stacking lines.
    #[inline]
    pub fn line_height(self) -> u32 {
        self.mono().character_size.height
    }

    /// Height of unaccented flat capitals and digits, excluding top bearing and descenders.
    #[inline]
    pub const fn cap_height(self) -> u32 {
        match self {
            Font::Caption => 13,
            Font::Label => 15,
            Font::Body => 18,
            Font::Display => 20,
            Font::Huge => 40,
        }
    }

    /// Capital ink top relative to the cell-top anchor used by [`draw_text`].
    #[inline]
    pub fn cap_top(self) -> u32 {
        self.cap_bottom() - self.cap_height()
    }

    /// Exclusive capital ink bottom relative to the cell-top anchor.
    #[inline]
    pub fn cap_bottom(self) -> u32 {
        self.mono().baseline + 1
    }

    /// Capital ink centre relative to the cell-top anchor, for adjacent icons.
    #[inline]
    pub fn cap_mid(self) -> u32 {
        self.cap_top() + self.cap_height() / 2
    }
}

/// Horizontal placement of a string relative to its anchor's x.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// Anchor is the left edge.
    Left,
    /// Anchor is the horizontal center.
    Center,
    /// Anchor is the right edge.
    Right,
}

/// Pixel width `s` occupies in `font`. Exact for the monospace face.
#[inline]
pub fn text_width(s: &str, font: Font) -> u32 {
    font.char_width() * s.chars().count() as u32
}

/// Visible vertical ink bounds of one line, relative to its cell-top anchor; blank text has none.
/// It scans only rows outside the bounds already found, so it needs no glyph table.
pub fn text_ink_bounds(s: &str, font: Font) -> Option<core::ops::Range<i32>> {
    let mono = font.mono();
    let (w, h) = (mono.character_size.width, mono.character_size.height);
    let per_row = mono.image.size().width / w;
    let (mut top, mut bottom) = (h, 0);
    for c in s.chars() {
        let glyph = mono.glyph_mapping.index(c) as u32;
        let (gx, gy) = (glyph % per_row * w, glyph / per_row * h);
        let row_has_ink =
            |y| (0..w).any(|x| mono.image.pixel(Point::new((gx + x) as i32, (gy + y) as i32)) == Some(BinaryColor::On));
        if let Some(y) = (0..top).find(|&y| row_has_ink(y)) {
            top = y;
        }
        if let Some(y) = (bottom..h).rev().find(|&y| row_has_ink(y)) {
            bottom = y + 1;
        }
    }
    (top < bottom).then_some(top as i32..bottom as i32)
}

/// Whether the text tiers can render `c` as a real glyph rather than the silent `?` fallback.
///
/// The four text tiers share one `LATIN` glyph strip, and any other char maps to `?`'s slot. This
/// reads that mapping off the actual font, so callers are pinned to the real coverage rather than
/// a hand-copied range. The digits-only `Huge` clock tier carries no user-facing copy.
#[inline]
pub fn glyph_supported(c: char) -> bool {
    // Any text tier shares the `LATIN` mapping, so the Body cut stands in for all of them. An
    // unmapped char resolves to `?`'s fallback slot, so `c` is covered if it lands on a different
    // slot, except `?` itself, which legitimately owns that slot.
    let mapping = Font::Body.mono().glyph_mapping;
    c == '?' || mapping.index(c) != mapping.index('?')
}

/// The ink of one glyph row as bits, the leftmost pixel in bit `w - 1`.
fn glyph_row(strip: &[u8], w: u32, glyph: u32, row: u32, h: u32) -> u32 {
    // Sixteen cells to a strip row, so a strip row is `2 * w` bytes.
    let stride = 2 * w as usize;
    let x0 = (glyph % 16 * w) as usize;
    let base = (glyph / 16 * h + row) as usize * stride + x0 / 8;
    let mut bits = 0u64;
    for i in 0..5 {
        bits = bits << 8 | u64::from(strip.get(base + i).copied().unwrap_or(0));
    }
    ((bits >> (40 - (x0 % 8) as u32 - w)) & ((1u64 << w) - 1)) as u32
}

/// Fill the set bits of `bits` as horizontal runs on row `y`. Bit `n - 1` is the pixel at `x`.
/// Out of line: the two text passes share one copy per draw target.
#[inline(never)]
fn fill_runs<D: DrawTarget>(target: &mut D, bits: u64, n: u32, x: i32, y: i32, color: D::Color) {
    let mut rest = bits << (64 - n);
    let mut at = x;
    while rest != 0 {
        let gap = rest.leading_zeros();
        rest <<= gap;
        let len = (!rest).leading_zeros();
        let _ = target.fill_solid(&Rectangle::new(Point::new(at + gap as i32, y), Size::new(len, 1)), color);
        at += (gap + len) as i32;
        rest = if len == 64 { 0 } else { rest << len };
    }
}

/// Walk the glyphs of `s` in the layout of embedded-graphics' `Text` with a top baseline: one
/// line per `\n`, each aligned on `anchor.x`. Returns the position after the last glyph.
fn for_each_glyph(s: &str, anchor: Point, font: Font, align: TextAlign, mut visit: impl FnMut(u32, Point)) -> Point {
    let mono = font.mono();
    let (w, h) = (mono.character_size.width as i32, mono.character_size.height as i32);
    let mut next = anchor;
    for (i, line) in s.split('\n').enumerate() {
        // The alignment measures the line with its carriage return, as embedded-graphics does.
        let width = w * line.chars().count() as i32;
        let line = line.strip_suffix('\r').unwrap_or(line);
        let x = match align {
            TextAlign::Left => anchor.x,
            TextAlign::Center => anchor.x - (width - 1) / 2,
            TextAlign::Right => anchor.x - (width - 1),
        };
        next = Point::new(x, anchor.y + i as i32 * h);
        for c in line.chars() {
            visit(mono.glyph_mapping.index(c) as u32, next);
            next.x += w;
        }
    }
    next
}

/// Draw `s` with its top-left, top-centre or top-right at `anchor`, per `align`. Returns the
/// position after the last glyph.
///
/// A glyph row goes to the target as runs of `fill_solid`, not as pixels, which is what keeps a
/// screen of text cheap on the device.
pub fn draw_text<D>(target: &mut D, s: &str, anchor: Point, font: Font, align: TextAlign, color: D::Color) -> Point
where
    D: DrawTarget,
{
    let (w, h) = (font.char_width(), font.line_height());
    let strip = font.strip();
    for_each_glyph(s, anchor, font, align, |glyph, at| {
        for row in 0..h {
            let bits = glyph_row(strip, w, glyph, row, h);
            fill_runs(target, u64::from(bits), w, at.x, at.y + row as i32, color);
        }
    })
}

/// [`draw_text`] in `ink` over a one-pixel `halo`: every pixel that touches the ink from the
/// left, right, top or bottom. The same pixels as the string drawn four times at one pixel's
/// offset in `halo` and then once in `ink`, in two passes over the glyph rows.
pub fn draw_text_halo<D>(
    target: &mut D,
    s: &str,
    anchor: Point,
    font: Font,
    align: TextAlign,
    ink: D::Color,
    halo: D::Color,
) where
    D: DrawTarget,
{
    let (w, h) = (font.char_width(), font.line_height());
    let strip = font.strip();
    // The halo of the whole string first, so no glyph's halo covers its neighbour's ink.
    for_each_glyph(s, anchor, font, align, |glyph, at| {
        // Rows shifted one bit left, so the halo's left column has a bit to land in.
        let row = |r: i32| {
            if (0..h as i32).contains(&r) {
                u64::from(glyph_row(strip, w, glyph, r as u32, h)) << 1
            } else {
                0
            }
        };
        for r in -1..=h as i32 {
            let here = row(r);
            let around = here << 1 | here >> 1 | row(r - 1) | row(r + 1);
            fill_runs(target, around, w + 3, at.x - 2, at.y + r, halo);
        }
    });
    draw_text(target, s, anchor, font, align, ink);
}

/// Draw a text run counter-clockwise from `bottom_left`, optionally downsampling the source bitmap
/// by an integer `divisor`. Each output pixel is on when any source pixel in its `divisor` square
/// is on, so the thin Terminus strokes stay legible after reduction.
pub fn draw_text_ccw<D>(target: &mut D, s: &str, bottom_left: Point, font: Font, divisor: u32, color: D::Color)
where
    D: DrawTarget,
{
    let divisor = divisor.max(1);
    let mono = font.mono();
    let cell_w = mono.character_size.width;
    let cell_h = mono.character_size.height;
    let out_w = cell_w.div_ceil(divisor);
    let out_h = cell_h.div_ceil(divisor);
    let glyphs_per_row = mono.image.size().width / cell_w;
    let image = mono.image;

    let pixels = s.chars().enumerate().flat_map(move |(char_i, c)| {
        let glyph = mono.glyph_mapping.index(c) as u32;
        let glyph_x = glyph % glyphs_per_row * cell_w;
        let glyph_y = glyph / glyphs_per_row * cell_h;
        (0..out_w).flat_map(move |out_x| {
            (0..out_h).filter_map(move |out_y| {
                let on = (0..divisor).any(|dx| {
                    let source_x = out_x * divisor + dx;
                    source_x < cell_w
                        && (0..divisor).any(|dy| {
                            let source_y = out_y * divisor + dy;
                            source_y < cell_h
                                && image.pixel(Point::new((glyph_x + source_x) as i32, (glyph_y + source_y) as i32))
                                    == Some(BinaryColor::On)
                        })
                });
                on.then(|| {
                    let run_x = char_i as i32 * out_w as i32 + out_x as i32;
                    Pixel(Point::new(bottom_left.x + out_y as i32, bottom_left.y - 1 - run_x), color)
                })
            })
        })
    });
    let _ = target.draw_iter(pixels);
}

/// The glyph-cell box `s` occupies when drawn at `anchor` with `align`. Exact for the monospace
/// face; a `\n` starts a new cell row, aligned about the same anchor.
pub fn text_box(s: &str, anchor: Point, font: Font, align: TextAlign) -> Rectangle {
    let (mut x0, mut x1) = (i32::MAX, i32::MIN);
    for line in s.lines() {
        let w = text_width(line, font) as i32;
        let left = match align {
            TextAlign::Left => anchor.x,
            TextAlign::Center => anchor.x - w / 2,
            TextAlign::Right => anchor.x - (w - 1),
        };
        x0 = x0.min(left);
        x1 = x1.max(left + w);
    }
    let rows = s.lines().count() as i32;
    if rows == 0 {
        return crate::canvas::rect(anchor.x, anchor.y, 0, 0);
    }
    crate::canvas::rect(x0, anchor.y, x1 - x0, rows * font.line_height() as i32)
}

#[cfg(test)]
mod blit_tests {
    use super::{draw_text, draw_text_halo, Font, TextAlign};
    use embedded_graphics::{
        mono_font::MonoTextStyle,
        pixelcolor::Rgb565,
        prelude::*,
        primitives::Rectangle,
        text::{Alignment, Baseline, Text, TextStyleBuilder},
    };

    const W: i32 = 420;
    const H: i32 = 150;

    struct Grid(std::vec::Vec<u16>);
    impl Grid {
        fn new() -> Self {
            Grid(std::vec![0; (W * H) as usize])
        }
    }
    impl OriginDimensions for Grid {
        fn size(&self) -> Size {
            Size::new(W as u32, H as u32)
        }
    }
    impl DrawTarget for Grid {
        type Color = Rgb565;
        type Error = core::convert::Infallible;
        fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(&mut self, pixels: I) -> Result<(), Self::Error> {
            for Pixel(p, c) in pixels {
                if (0..W).contains(&p.x) && (0..H).contains(&p.y) {
                    self.0[(p.y * W + p.x) as usize] = c.into_storage();
                }
            }
            Ok(())
        }
        fn fill_solid(&mut self, area: &Rectangle, color: Rgb565) -> Result<(), Self::Error> {
            self.draw_iter(area.points().map(|p| Pixel(p, color)))
        }
    }

    /// The embedded-graphics text path the blitter replaces.
    fn reference(target: &mut Grid, s: &str, anchor: Point, font: Font, align: TextAlign, color: Rgb565) -> Point {
        let character_style = MonoTextStyle::new(font.mono(), color);
        let alignment = match align {
            TextAlign::Left => Alignment::Left,
            TextAlign::Center => Alignment::Center,
            TextAlign::Right => Alignment::Right,
        };
        let text_style = TextStyleBuilder::new().alignment(alignment).baseline(Baseline::Top).build();
        Text::with_text_style(s, anchor, character_style, text_style).draw(target).unwrap()
    }

    #[test]
    fn the_right_aligned_text_box_is_the_drawn_glyph_cells() {
        let (font, anchor) = (Font::Body, Point::new(200, 20));
        let mut x0 = i32::MAX;
        super::for_each_glyph("12:34", anchor, font, TextAlign::Right, |_, at| x0 = x0.min(at.x));
        let w = super::text_width("12:34", font) as i32;
        let cells = Rectangle::new(Point::new(x0, anchor.y), Size::new(w as u32, font.line_height()));
        assert_eq!(super::text_box("12:34", anchor, font, TextAlign::Right), cells);
    }

    #[test]
    fn the_run_blitter_draws_the_pixels_of_the_embedded_graphics_text() {
        let strings = [
            "",
            "12:34",
            "Emmendingen",
            "Zürich Höngg ÀÉÎõü ßÿ Łódź",
            "two\nlines here",
            "crlf\r\nline",
            "?~{}|_^`@#$%&*()[]",
            "\u{4e2d} unmapped",
        ];
        let (ink, halo) = (Rgb565::new(31, 0, 0), Rgb565::new(0, 63, 0));
        for font in [Font::Caption, Font::Label, Font::Body, Font::Display, Font::Huge] {
            for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                for s in strings {
                    for anchor in [Point::new(200, 20), Point::new(3, -5), Point::new(415, 140), Point::new(-40, 60)] {
                        let (mut want, mut got) = (Grid::new(), Grid::new());
                        let end_want = reference(&mut want, s, anchor, font, align, ink);
                        let end_got = draw_text(&mut got, s, anchor, font, align, ink);
                        assert!(want.0 == got.0, "ink differs: {font:?} {align:?} {s:?} at {anchor:?}");
                        assert_eq!(end_want, end_got, "end position: {font:?} {align:?} {s:?}");

                        let (mut want, mut got) = (Grid::new(), Grid::new());
                        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                            reference(&mut want, s, anchor + Point::new(dx, dy), font, align, halo);
                        }
                        reference(&mut want, s, anchor, font, align, ink);
                        draw_text_halo(&mut got, s, anchor, font, align, ink, halo);
                        assert!(want.0 == got.0, "halo differs: {font:?} {align:?} {s:?} at {anchor:?}");
                    }
                }
            }
        }
    }
}
