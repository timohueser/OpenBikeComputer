//! The foot: the line at the bottom of a screen that names the physical keys. It is the only
//! place that names them. Setup shows it on every titled step. Elsewhere a screen shows it when
//! nothing on it can be selected and Back cancels work in progress, or when a hold acts on the
//! focused list item.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use super::rows::ROW_X;
use crate::screen::palette;
use crate::settings::Language;
use crate::{t, Msg};

/// The height of the foot band, above the 8 px bottom margin.
pub(crate) const FOOT_H: i32 = 40;

/// One piece of a foot, laid out left to right.
#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    /// The Up and Down glyphs, for a screen where they choose.
    UpDown,
    Text(&'a str),
    /// Select, as the amber key that the catalog names.
    Ok,
    /// Back, outlined and named as the button is.
    Back,
}

/// The gap between two parts.
const GAP: i32 = 8;
/// Half the size of one Up or Down glyph.
const ARROW_K: i32 = 5;

/// Draw the foot: a rule, then the `parts` centred in one line. An empty text is left out, so a
/// translation can put the key first. The text takes the Label font, or the Caption font when a
/// translation is too long for it. `lang` names the Select key.
pub(crate) fn foot(cv: &mut impl Surface, w: i32, h: i32, lang: Language, parts: &[Part]) {
    use palette::*;
    let ok = t(Msg::SetupOk, lang);
    let parts = || parts.iter().filter(|part| !matches!(part, Part::Text("")));
    let top = h - 8 - FOOT_H;
    cv.hline(ROW_X, top, w - 2 * ROW_X, RULE);
    let span = (top, FOOT_H);
    let cy = top + FOOT_H / 2;

    let width = |font: Font| {
        let one = |part: &Part| match part {
            Part::UpDown => 4 * ARROW_K + 3,
            Part::Text(text) => text_width(text, font) as i32,
            Part::Ok => key_w(ok, font),
            Part::Back => key_w("BACK", font),
        };
        parts().map(one).sum::<i32>() + GAP * (parts().count() as i32 - 1).max(0)
    };
    let font = if width(Font::Label) <= w - 2 * ROW_X { Font::Label } else { Font::Caption };

    let mut x = (w - width(font)) / 2;
    for part in parts() {
        match *part {
            Part::UpDown => {
                let k = ARROW_K;
                cv.triangle(Point::new(x + k, cy - k), Point::new(x, cy + k), Point::new(x + 2 * k, cy + k), INK);
                let down = x + 2 * k + 3;
                cv.triangle(
                    Point::new(down, cy - k),
                    Point::new(down + 2 * k, cy - k),
                    Point::new(down + k, cy + k),
                    INK,
                );
                x += 4 * k + 3;
            }
            Part::Text(text) => {
                cv.text_vcentered(text, x, span, font, TextAlign::Left, SUBTEXT);
                x += text_width(text, font) as i32;
            }
            Part::Ok | Part::Back => {
                let (label, ok) = if matches!(part, Part::Ok) { (ok, true) } else { ("BACK", false) };
                let pill = rect(x, cy - 12, key_w(label, font), 24);
                if ok {
                    cv.round(pill, 6, AMBER);
                } else {
                    cv.round_outline(pill, 6, INK);
                }
                let ink = if ok { ON_ACCENT } else { INK };
                cv.text_vcentered(label, x + key_w(label, font) / 2, span, font, TextAlign::Center, ink);
                x += key_w(label, font);
            }
        }
        x += GAP;
    }
}

/// The width of a key pill.
fn key_w(label: &str, font: Font) -> i32 {
    text_width(label, font) as i32 + 16
}
