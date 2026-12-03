//! Setup's sensors step: the three sensor slots, each with a drawing of its sensor, and the scan
//! list for one slot, which shows how to wake the sensor while it searches.

use obc_render::{
    text::{Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::screen::settings::{kind_msg, status_line, wake_msg, SensorScanScreen};
use crate::settings::{Settings, SetupStep, SENSOR_SLOTS};
use crate::Msg;

use super::super::vocab::art;
use super::super::vocab::foot::{foot, Part};
use super::super::vocab::list::on_step;
use super::super::vocab::marquee::fit;
use super::super::vocab::rows::{raised, row_rect, Guard, ROW_GAP, ROW_ONE, ROW_TWO};
use super::super::{palette, Ctx, Render, Screen, Transition};
use super::{back, body_bottom, cap_at, continue_row, finish, fit_font, scan_title, title_bar, LIST_TOP};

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

/// The sensors step's scan list for one slot: the scan page of Settings in the setup chrome, with
/// the foot that names the keys over the hits too.
#[derive(Debug)]
pub struct SetupSensorScanScreen(SensorScanScreen);

impl SetupSensorScanScreen {
    pub fn new(slot: u8) -> Self {
        SetupSensorScanScreen(SensorScanScreen::new(slot))
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        self.0.handle(g, cx)
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Sensors, rx.t(scan_title(self.0.slot as usize)));
        self.0.draw_body(cv, rx, body_bottom(h));
        if !self.0.searching(rx.sensor_scan_hits) {
            foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
        }
    }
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
