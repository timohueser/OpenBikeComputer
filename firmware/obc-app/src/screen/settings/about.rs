//! The About page: the credits for the map data, the terrain layer and the firmware, one page each.
//!
//! The rendered map is a Produced Work under the ODbL, and the device is offline, so the notice
//! must be on the glass. Up and Down turn the pages.

use core::fmt::Write as _;

use embedded_graphics::prelude::Point;
use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::screen::vocab::art::{self, Icon};
use crate::screen::vocab::chrome::{fit_font, title_frame, wrapped_line_pitch, WrappedLines};
use crate::screen::{palette, Ctx, Render, Transition};
use crate::Msg;

/// One block of a credit page: its font, its ink and its text, wrapped to the panel.
type Block = (Font, u16, &'static str);

/// The OSMF requested credit and the licence. Legal formulas are not translated. A test compares
/// them with the `osm-planet` entry of data/sources.toml; the link is the OSMF copyright page,
/// which the registry does not hold.
const OSM_CREDIT: &str = "\u{00a9} OpenStreetMap contributors";
const OSM_LICENCE: &str = "Open Database License (ODbL)";

/// The `copernicus-glo-30` credit of data/sources.toml. The licence requires the exact notice.
const COPERNICUS: &str = "produced using Copernicus WorldDEM-30 \u{00a9} DLR e.V. 2010-2014 and \u{00a9} Airbus \
                          Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union \
                          and ESA; all rights reserved";

/// The three credit pages: a translated name and its icon over untranslated blocks.
const PAGES: [(Msg, Icon, &[Block]); 3] = [
    (
        Msg::AboutMapData,
        Icon::Map,
        &[
            (Font::Body, palette::INK, OSM_CREDIT),
            (Font::Label, palette::INK, OSM_LICENCE),
            (Font::Label, palette::SUBTEXT, "openstreetmap.org/copyright"),
        ],
    ),
    (Msg::AboutElevation, Icon::Peak, &[(Font::Label, palette::INK, COPERNICUS)]),
    (
        Msg::AboutFirmware,
        Icon::Code,
        &[
            (Font::Display, palette::INK, "GPL-3.0"),
            (Font::Label, palette::SUBTEXT, "github.com/timohueser/OpenBikeComputer"),
        ],
    ),
];

/// The left edge and the width of the page text: eighteen Label cells, which the Copernicus
/// notice needs to fit one page.
const X: i32 = 14;
const TEXT_W: i32 = 18 * 12;
/// The top of the first block, and the room between blocks.
const BLOCKS_TOP: i32 = 92;
const BLOCK_GAP: i32 = 26;

/// Lay out `blocks` from [`BLOCKS_TOP`], passing each line to `emit` with its top. Returns the
/// bottom of the last line's cell.
fn layout(blocks: &[Block], mut emit: impl FnMut(Font, u16, &str, i32)) -> i32 {
    let mut y = BLOCKS_TOP - BLOCK_GAP;
    let mut bottom = y;
    for &(font, ink, text) in blocks {
        y += BLOCK_GAP;
        let mut lines = WrappedLines::new(text, TEXT_W, font);
        while let Some(line) = lines.next() {
            emit(font, ink, line, y);
            bottom = y + font.line_height() as i32;
            y += wrapped_line_pitch(font);
        }
    }
    bottom
}

#[derive(Debug, Default)]
pub struct AboutScreen {
    page: usize,
}

impl AboutScreen {
    pub fn new() -> Self {
        AboutScreen { page: 0 }
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => {
                self.page = (self.page as i32 + n).clamp(0, PAGES.len() as i32 - 1) as usize;
                Transition::None
            }
            Gesture::Back => Transition::Pop,
            Gesture::Press | Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let mut count = heapless::String::<8>::new();
        let _ = write!(count, "{}/{}", self.page + 1, PAGES.len());
        title_frame(cv, w, h, rx.t(Msg::AboutTitle), &count);
        // The carets left of the count show which way the pages turn.
        let cx = w - 14 - text_width(&count, Font::Label) as i32 - 7;
        for (shown, cy, d) in [(self.page > 0, 16, -3), (self.page + 1 < PAGES.len(), 24, 3)] {
            if shown {
                cv.line(Point::new(cx - 3, cy), Point::new(cx, cy + d), BAR_TEXT);
                cv.line(Point::new(cx, cy + d), Point::new(cx + 3, cy), BAR_TEXT);
            }
        }

        let (name, icon, blocks) = PAGES[self.page];
        art::icon(cv, icon, Point::new(X + 12, 61), INK, PARCHMENT);
        let name = rx.t(name);
        let font = fit_font(name, w - X - (X + 38), &[Font::Body, Font::Label]);
        cv.text(name, Point::new(X + 38, 47), font, TextAlign::Left, INK);
        cv.hline(X, 78, w - 2 * X, RULE);
        layout(blocks, |font, ink, line, y| {
            cv.text(line, Point::new(X, y), font, TextAlign::Left, ink);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppState;

    fn run(scr: &mut AboutScreen, g: Gesture) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = crate::Settings::default();
        let mut act = crate::activity::Activity::new(crate::Mode::Idle);
        let mut cx = crate::screen::test_ctx(&mut st, &mut act, &mut s);
        scr.handle(g, &mut cx)
    }

    #[test]
    fn up_and_down_turn_the_pages_and_stop_at_the_ends() {
        let mut scr = AboutScreen::new();
        run(&mut scr, Gesture::Step(-1));
        assert_eq!(scr.page, 0, "there is no page above the first");
        for _ in 0..5 {
            run(&mut scr, Gesture::Step(1));
        }
        assert_eq!(scr.page, PAGES.len() - 1, "the pages stop at the last");
        assert!(matches!(run(&mut scr, Gesture::Press), Transition::None));
        assert!(matches!(run(&mut scr, Gesture::Back), Transition::Pop));
    }

    #[test]
    fn each_page_fits_the_panel() {
        for (page, (_, _, blocks)) in PAGES.iter().enumerate() {
            let bottom = layout(blocks, |font, _, line, _| {
                assert!(text_width(line, font) as i32 <= TEXT_W, "page {page}: {line:?} runs past the panel");
            });
            assert!(bottom <= 320 - 6, "page {page} ends at {bottom}, under the frame");
        }
    }

    #[test]
    fn the_credits_are_the_registry_wording() {
        use obc_data::sources::{attribution, embedded};
        assert_eq!(COPERNICUS, attribution("copernicus-glo-30"));
        assert_eq!(OSM_CREDIT, attribution("osm-planet"));
        // `ODbL-1.0` is the SPDX id; the glass names the licence and its short name.
        let licence = embedded("osm-planet").licence.as_deref().unwrap().split('-').next().unwrap();
        assert_eq!(OSM_LICENCE, format!("Open Database License ({licence})"));
    }
}
