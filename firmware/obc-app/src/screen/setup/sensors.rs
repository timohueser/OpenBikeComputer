//! Setup's sensors step: the three sensor slots, each with a drawing of its sensor, and the scan
//! list for one slot, which shows how to wake the sensor while it searches.

use core::fmt::Write;

use embedded_graphics::primitives::Rectangle;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::screen::settings::{kind_msg, status_line, wake_msg, SensorScanScreen};
use crate::settings::{Settings, SetupStep, SENSOR_SLOTS};
use crate::Msg;

use super::super::vocab::chrome::{copy_w, wrapped, TITLE_BAR_H};
use super::super::vocab::fmt::write_ble_address;
use super::super::vocab::foot::{foot, Part};
use super::super::vocab::list::{on_step, scrollbar, window_start};
use super::super::vocab::marquee::fit;
use super::super::vocab::rows::{raised, row_rect, Guard, ROW_GAP, ROW_ONE, ROW_TWO, ROW_X};
use super::super::{palette, Ctx, Render, Screen, Transition};
use super::{art, back, body_bottom, cap_at, continue_row, finish, fit_font, scan_title, title_bar, LIST_TOP};

/// The sensors step: the three slots of Settings' Sensors page over Skip, which reads Continue
/// once a sensor is saved. Select on a slot opens the scan list for its kind, where a pick saves
/// the sensor and returns here. An empty slot says how to wake its sensor, and a saved one shows
/// its live status.
#[derive(Debug, Default)]
pub struct SetupSensorsScreen {
    /// A slot, or [`SKIP`].
    selected: usize,
}

/// The Skip row's index, after the slots.
const SKIP: usize = SENSOR_SLOTS;

/// How many sensors the rider saved.
pub(super) fn saved(s: &Settings) -> usize {
    s.saved_sensors.iter().filter(|s| s.present).count()
}

/// Where a row's drawing starts, and where its text starts, from the row's left edge.
const ROW_ART_DX: i32 = 7;
const ROW_TEXT_DX: i32 = 58;

impl SetupSensorsScreen {
    /// The cursor opens on Continue when a sensor is already saved, and on the first slot if not.
    pub fn new(s: &Settings) -> Self {
        SetupSensorsScreen { selected: if saved(s) > 0 { SKIP } else { 0 } }
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => on_step(&mut self.selected, n, SKIP + 1),
            Gesture::Press if self.selected == SKIP => finish(SetupStep::Sensors, cx),
            Gesture::Press => {
                Transition::Push(Screen::SetupSensorScan(SetupSensorScanScreen::new(self.selected as u8)))
            }
            Gesture::Back => back(SetupStep::Sensors, cx),
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Sensors, rx.t(Msg::SensorsTitle));
        for (slot, sensor) in rx.settings.saved_sensors.iter().enumerate() {
            let row = row_rect(LIST_TOP + slot as i32 * (ROW_TWO + ROW_GAP), w, ROW_TWO);
            let selected = slot == self.selected;
            let ink = raised(cv, row, selected, Guard::Press, 0.0);
            let bg = if selected { AMBER } else { PARCHMENT };
            let art_y = row.center().y - art::SENSOR_UNITS.1 as i32 / 2;
            art::sensor(cv, slot, row.top_left.x + ROW_ART_DX, art_y, 1.0, bg);
            let mut line = heapless::String::<24>::new();
            if sensor.present {
                let status = rx.sensor_status.get(slot).copied().unwrap_or_default();
                status_line(&mut line, true, status, rx.settings.language);
            } else {
                let _ = line.push_str(rx.t(wake_msg(slot)));
            }
            let x = row.top_left.x + ROW_TEXT_DX;
            let room = row.top_left.x + row.size.width as i32 - 4 - x;
            let name = rx.t(kind_msg(slot));
            let font = fit_font(name, room, &[Font::Label, Font::Caption]);
            cv.text(&fit(name, room, font), cap_at(x, row.top_left.y + 6, font), font, TextAlign::Left, ink);
            let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
            let line = fit(&line, room, Font::Caption);
            cv.text(&line, cap_at(x, row.top_left.y + 31, Font::Caption), Font::Caption, TextAlign::Left, sub);
        }
        let y = body_bottom(h) - ROW_ONE;
        continue_row(cv, rx, y, saved(rx.settings) > 0, self.selected == SKIP);
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// The sensors step's scan list for one slot. While it has found nothing, the page says how to
/// wake the sensor over a large drawing of it. Then a small drawing heads the hits, each with its
/// signal before its name.
#[derive(Debug)]
pub struct SetupSensorScanScreen(SensorScanScreen);

/// The top of the first hit, under the head and its rule.
const HITS_TOP: i32 = TITLE_BAR_H + 78;
/// The signal column's divider, from a hit's left edge.
const DIVIDER_DX: i32 = 80;

impl SetupSensorScanScreen {
    pub fn new(slot: u8) -> Self {
        SetupSensorScanScreen(SensorScanScreen::new(slot))
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        self.0.handle(g, cx)
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let slot = self.0.slot as usize;
        title_bar(cv, w, h, SetupStep::Sensors, rx.t(scan_title(slot)));
        let searching = rx.t(Msg::SensorsScanning);
        let len = self.0.hits(rx.sensor_scan_hits).count();
        if len == 0 {
            let wake = rx.t(wake_msg(slot));
            wrapped(cv, wake, w / 2, cap_at(0, TITLE_BAR_H + 29, Font::Body).y, copy_w(w), Font::Body, INK);
            let k = 3.0;
            let (aw, ah) = (art::SENSOR_UNITS.0 * k, art::SENSOR_UNITS.1 * k);
            art::sensor(cv, slot, w / 2 - aw as i32 / 2, TITLE_BAR_H + 107 - ah as i32 / 2, k, PARCHMENT);
            cv.text(searching, cap_at(w / 2, TITLE_BAR_H + 166, Font::Label), Font::Label, TextAlign::Center, SUBTEXT);
            foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::ExitCancel)), Part::Back]);
            return;
        }

        let k = 1.6;
        let art_x = ROW_X + 11;
        art::sensor(cv, slot, art_x, TITLE_BAR_H + 16, k, PARCHMENT);
        let text_x = art_x + (art::SENSOR_UNITS.0 * k) as i32 + 8;
        cv.text(searching, cap_at(text_x, TITLE_BAR_H + 27, Font::Caption), Font::Caption, TextAlign::Left, SUBTEXT);
        cv.hline(ROW_X, HITS_TOP - 14, w - 2 * ROW_X, RULE);

        let selected = self.0.cursor(len);
        let visible = ((body_bottom(h) - HITS_TOP + ROW_GAP) / (ROW_ONE + ROW_GAP)).max(1) as usize;
        let first = window_start(selected, visible, len);
        for (i, hit) in self.0.hits(rx.sensor_scan_hits).enumerate().skip(first).take(visible) {
            let row = row_rect(HITS_TOP + (i - first) as i32 * (ROW_ONE + ROW_GAP), w, ROW_ONE);
            let mut addr = heapless::String::<24>::new();
            if hit.name.is_empty() {
                write_ble_address(&mut addr, &hit.addr);
            }
            let name = if hit.name.is_empty() { addr.as_str() } else { hit.name.as_str() };
            hit_row(cv, row, hit.rssi, name, i == selected);
        }
        scrollbar(cv, w - 8, HITS_TOP, body_bottom(h) - HITS_TOP, len, first, visible);
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// One hit: its signal in dBm, a divider, then its name.
fn hit_row(cv: &mut impl Surface, row: Rectangle, rssi: i8, name: &str, selected: bool) {
    use palette::*;
    let ink = raised(cv, row, selected, Guard::Press, 0.0);
    let (x, span) = (row.top_left.x, (row.top_left.y, row.size.height as i32));
    let divider = x + DIVIDER_DX;
    let unit_x = divider - 34;
    let mut value = heapless::String::<8>::new();
    let _ = write!(value, "{rssi}");
    let font = fit_font(&value, unit_x - x - 6, &[Font::Label, Font::Caption]);
    cv.text_vcentered(&value, unit_x - 2, span, font, TextAlign::Right, ink);
    let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
    cv.text_vcentered("dBm", unit_x, span, Font::Caption, TextAlign::Left, sub);
    cv.fill(rect(divider, span.0 + 7, 1, span.1 - 14), if selected { WOOD } else { RULE });
    let name_x = divider + 6;
    let room = x + row.size.width as i32 - 4 - name_x;
    let font = if text_width(name, Font::Label) as i32 <= room { Font::Label } else { Font::Caption };
    cv.text_vcentered(&fit(name, room, font), name_x, span, font, TextAlign::Left, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cursor opens on the first slot, and on Continue once a sensor is saved.
    #[test]
    fn the_sensors_step_opens_on_continue_once_a_sensor_is_saved() {
        let mut s = Settings::default();
        assert_eq!(SetupSensorsScreen::new(&s).selected, 0);
        s.saved_sensors[1] = crate::settings::SavedSensor::saved(1, [1, 2, 3, 4, 5, 6]);
        assert_eq!(SetupSensorsScreen::new(&s).selected, SKIP);
    }
}
