//! Emergency information remains readable without a map or a connected phone.

use super::{
    palette::*,
    vocab::{
        chrome::title_frame,
        marquee::fit,
        rows::{self, Guard},
    },
    Ctx, Prepare, Render, Transition,
};
use crate::{Gesture, Msg};
use core::fmt::Write;
use embedded_graphics::prelude::Point;
use heapless::String;
use obc_map_scene::{cos_lat, delta_m, ground_dist_m_cl, BBox};
use obc_ports::Fix;
use obc_reader::Settlement;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

#[derive(Debug, Default)]
pub struct HelpScreen {
    pub(crate) signal: bool,
    position: Option<(i32, i32)>,
    age_s: Option<u32>,
    live: bool,
    elevation: Option<i32>,
    queried: Option<(i32, i32)>,
    nearest: Option<Settlement>,
}

impl HelpScreen {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn refresh(&mut self, fix: Option<Fix>, age: Option<u32>, live: bool, elevation: Option<i32>) -> bool {
        let position = fix.filter(|f| obc_formats::geo::valid_position(f.lon, f.lat)).map(|f| (f.lon, f.lat));
        let live = live && position.is_some();
        let changed = (self.position, self.age_s, self.live, self.elevation) != (position, age, live, elevation);
        self.position = position;
        self.age_s = age;
        self.live = live;
        self.elevation = elevation;
        changed
    }

    pub(crate) fn needs_reader(&self) -> bool {
        self.position.is_some_and(|(lon, lat)| self.queried != Some((lon / 1_000, lat / 1_000)))
    }

    pub(crate) fn prepare(&mut self, px: &mut Prepare) {
        if !self.needs_reader() {
            return;
        }
        let Some((lon, lat)) = self.position else { return };
        self.queried = Some((lon / 1_000, lat / 1_000));
        self.nearest = None;
        let Some(reader) = px.reader else { return };
        let cl = cos_lat(lat).max(0.01);
        let dx = (90_000.0 / cl) as i32;
        let bounds = BBox {
            min_lon: lon.saturating_sub(dx).max(-180_000_000),
            max_lon: lon.saturating_add(dx).min(180_000_000),
            min_lat: lat.saturating_sub(90_000).max(-90_000_000),
            max_lat: lat.saturating_add(90_000).min(90_000_000),
        };
        let mut best = 10_000.0;
        let result = reader.visit_settlements_in(&bounds, |place| {
            let distance = ground_dist_m_cl((lon, lat), (place.lon, place.lat), cl);
            if distance < best {
                best = distance;
                self.nearest = Some(place);
            }
        });
        if result.is_err() {
            self.nearest = None;
        }
    }

    pub fn handle(&mut self, gesture: Gesture, cx: &mut Ctx) -> Transition {
        match gesture {
            Gesture::Back => return Transition::Pop,
            Gesture::Press if cx.state.sound_available => self.signal = !self.signal,
            _ => {}
        }
        Transition::None
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        title_frame(cv, rx.w, rx.h, rx.t(Msg::HelpTitle), "");
        // The Display digits carry one pixel more right bearing than the Caption text, so their
        // right edge sits one pixel further out to align the ink.
        let (right, value_right) = (rx.w - 16, rx.w - 15);
        if let Some((lon, lat)) = self.position {
            cv.text("WGS84 DD/DMS", Point::new(right, 10), Font::Caption, TextAlign::Right, BAR_TEXT);
            let status = if self.live { Msg::HelpCurrent } else { Msg::HelpLastKnown };
            let mut line = String::<48>::new();
            let _ = write!(line, "{}", rx.t(status));
            if let Some(seconds) = self.age_s {
                let _ = write!(line, " · ");
                if seconds < 60 {
                    let _ = write!(line, "{} s", seconds);
                } else if seconds < 3_600 {
                    let _ = write!(line, "{} min", seconds / 60);
                } else {
                    let _ = write!(line, "{} h", seconds / 3_600);
                }
            }
            cv.text(&fit(&line, rx.w - 28, Font::Caption), Point::new(14, 42), Font::Caption, TextAlign::Left, INK);
            for (top, label, value, dms) in [
                (62, Msg::HelpLat, decimal(lat), dms(lat, 'N', 'S')),
                (117, Msg::HelpLon, decimal(lon), dms(lon, 'E', 'W')),
            ] {
                let label = rx.t(label);
                cv.text(label, Point::new(14, top + 7), Font::Caption, TextAlign::Left, SUBTEXT);
                let room = right - 14 - text_width(label, Font::Caption) as i32 - 8;
                let font = if text_width(&value, Font::Display) as i32 <= room { Font::Display } else { Font::Body };
                cv.text(&value, Point::new(value_right, top), font, TextAlign::Right, INK);
                cv.text(&dms, Point::new(right, top + 28), Font::Caption, TextAlign::Right, INK);
            }
            if let Some(place) = &self.nearest {
                let (east, north) = delta_m((place.lon, place.lat), (lon, lat), cos_lat(lat));
                let distance = libm::sqrtf(east * east + north * north);
                let bearing = (libm::atan2f(east, north).to_degrees() + 360.0) % 360.0;
                let direction = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][((bearing + 22.5) / 45.0) as usize % 8];
                let mut line = String::<64>::new();
                let _ = write!(line, "{:.1}km {} {}", distance / 1_000.0, direction, place.name);
                cv.text(
                    &fit(&line, rx.w - 28, Font::Caption),
                    Point::new(14, 173),
                    Font::Caption,
                    TextAlign::Left,
                    INK,
                );
            }
            if !self.live {
                cv.text(rx.t(Msg::HelpAcquiring), Point::new(14, 194), Font::Caption, TextAlign::Left, SUBTEXT);
            } else if let Some(metres) = self.elevation {
                let mut height = String::<20>::new();
                let _ = write!(height, "{} m", metres);
                cv.text(&height, Point::new(14, 194), Font::Caption, TextAlign::Left, INK);
            }
        } else {
            let text = rx.t(Msg::HelpNoPosition);
            let font = if text_width(text, Font::Label) as i32 <= rx.w - 28 { Font::Label } else { Font::Caption };
            cv.text(text, Point::new(14, 78), font, TextAlign::Left, INK);
            cv.text(rx.t(Msg::HelpAcquiring), Point::new(14, 110), Font::Caption, TextAlign::Left, SUBTEXT);
        }

        cv.hline(14, 216, rx.w - 28, RULE);
        cv.text("112", Point::new(14, 218), Font::Display, TextAlign::Left, INK);
        cv.text(rx.t(Msg::HelpEmergency), Point::new(76, 223), Font::Label, TextAlign::Left, INK);
        cv.text(rx.t(Msg::HelpPhone), Point::new(14, 248), Font::Caption, TextAlign::Left, SUBTEXT);

        let area = rows::row_rect(275, rx.w, 35);
        if !rx.state.sound_available {
            cv.hline(14, 275, rx.w - 28, RULE);
            let text = rx.t(Msg::HelpNoSound);
            let font = if text_width(text, Font::Label) as i32 <= rx.w - 28 { Font::Label } else { Font::Caption };
            cv.text_vcentered(text, rx.w / 2, (276, 34), font, TextAlign::Center, SUBTEXT);
            return;
        }
        let ink = rows::raised(cv, area, true, Guard::Press, 0.0);
        if self.signal {
            rows::hold_fill(cv, area, 1.0, Guard::HoldLoses);
            rows::focus_edge(cv, area);
        }
        let label = rx.t(if self.signal { Msg::HelpStop } else { Msg::HelpSignal });
        let room = area.size.width as i32 - 12 - SPEAKER_W - SPEAKER_GAP;
        let font = if text_width(label, Font::Label) as i32 <= room { Font::Label } else { Font::Caption };
        let left = rx.w / 2 - (SPEAKER_W + SPEAKER_GAP + text_width(label, font) as i32) / 2;
        let cy = area.center().y;
        speaker(cv, Point::new(left, cy - 7), ink);
        cv.text_vcentered(
            label,
            left + SPEAKER_W + SPEAKER_GAP,
            (area.top_left.y, area.size.height as i32),
            font,
            TextAlign::Left,
            ink,
        );
    }
}

const SPEAKER_W: i32 = 19;
const SPEAKER_GAP: i32 = 8;

/// A loudspeaker with two sound waves, 19 × 16 px from its top-left corner.
fn speaker(cv: &mut impl Surface, at: Point, ink: u16) {
    let p = |x: i32, y: i32| at + Point::new(x, y);
    cv.fill(rect(at.x, at.y + 5, 11, 6), ink);
    cv.triangle(p(5, 5), p(10, 0), p(10, 5), ink);
    cv.triangle(p(5, 10), p(10, 15), p(10, 10), ink);
    for wave in [
        &[(13, 4), (14, 5), (14, 6), (15, 7), (15, 8), (14, 9), (14, 10), (13, 11)][..],
        &[(16, 1), (17, 2), (17, 3), (18, 4), (18, 11), (17, 12), (17, 13), (16, 14)][..],
    ] {
        for pair in wave.windows(2) {
            cv.line(p(pair[0].0, pair[0].1), p(pair[1].0, pair[1].1), ink);
        }
    }
}

fn decimal(coordinate: i32) -> String<16> {
    let mut out = String::new();
    if coordinate < 0 {
        let _ = out.push('-');
    }
    let rounded = (coordinate.unsigned_abs() + 5) / 10;
    let _ = write!(out, "{}.{:05}", rounded / 100_000, rounded % 100_000);
    out
}

fn dms(coordinate: i32, positive: char, negative: char) -> String<24> {
    let seconds = (u64::from(coordinate.unsigned_abs()) * 3_600 + 500_000) / 1_000_000;
    let mut out = String::new();
    let _ = write!(
        out,
        "{}°{:02}'{:02}\"{}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60,
        if coordinate < 0 { negative } else { positive }
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_and_stale_positions_never_use_the_map_camera() {
        let mut screen = HelpScreen::new();
        screen.refresh(None, None, false, None);
        assert_eq!(screen.position, None);
        assert!(!screen.needs_reader());
        let fix = Fix::at(46_590_800, 8_327_300);
        assert!(screen.refresh(Some(fix), Some(0), true, Some(1764)));
        assert!(screen.live);
        assert!(screen.refresh(Some(fix), Some(30), false, Some(1764)));
        assert!(!screen.live);
        assert_eq!(screen.position, Some((fix.lon, fix.lat)));
        assert_eq!(screen.age_s, Some(30));
        screen.refresh(Some(Fix::at(91_000_000, 0)), Some(0), true, None);
        assert_eq!(screen.position, None);
        assert!(!screen.live);
    }

    #[test]
    fn readout_preserves_hemispheres_and_carries_rounded_seconds() {
        assert_eq!(decimal(-1).as_str(), "-0.00000");
        assert_eq!(decimal(-179_999_999).as_str(), "-180.00000");
        assert_eq!(decimal(8_327_300).as_str(), "8.32730");
        assert_eq!(dms(8_999_999, 'E', 'W').as_str(), "9°00'00\"E");
        assert_eq!(dms(-1, 'N', 'S').as_str(), "0°00'00\"S");
        assert_eq!(dms(-180_000_000, 'E', 'W').as_str(), "180°00'00\"W");
    }
}
