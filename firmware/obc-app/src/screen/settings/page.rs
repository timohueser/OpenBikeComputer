//! The settings pages: one screen type over nine row tables. A page is a list of rows in the
//! shared row grammar. A door opens a page, a value opens the drawer editor as a sheet over the
//! page, a switch flips in place, an act does something (a destructive one on a hold), and an info
//! row is read-only.
//!
//! Editing is live: a commit writes into the shared [`Settings`](crate::Settings), and
//! [`App::apply_gesture`](crate::App::apply_gesture) flags the host to persist the change.

use core::fmt::Write as _;

use obc_render::{rect, Surface};

use crate::ble::{BleLink, BondStatus};
use crate::input::Gesture;
use crate::screen::context_drawer::{ContextDrawerScreen, ContextFacts, ContextToggle, ContextValue};
use crate::screen::vocab::art::Icon;
use crate::screen::vocab::chrome::LIST_TOP;
use crate::screen::vocab::list::{list_frame, scrollbar};
use crate::screen::vocab::rows::{self, Guard, Line2, ROW_GAP, ROW_ONE, ROW_X};
use crate::screen::{palette, Ctx, Render, Screen, Transition};
use crate::sensors::SensorPhase;
use crate::{t, Msg};

/// A page the hub or another page opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Door {
    Ride,
    Display,
    Sound,
    Connections,
    Power,
    System,
    StatFields,
    Sensors,
    DateTime,
    Language,
    Firmware,
    About,
    /// The factory reset's confirm page. A door lettered as the destructive act it leads to.
    Reset,
    /// The pairing code, the one setup shows.
    PairPhone,
}

/// Something a row does when pressed, or, for a destructive act, when held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Drop the phone bond. Guarded, and shown only while there is one to drop.
    ForgetPhone,
    /// Scan the card for an update. Inert while a ride records, because the install reboots.
    InstallUpdate,
}

/// A read-only line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Info {
    PhoneStatus,
    FwVersion,
    Map,
    CardFree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Door(Door),
    Value(ContextValue),
    Toggle(ContextToggle),
    Act(Act),
    Info(Info),
}

pub(crate) struct Row {
    pub label: Msg,
    pub item: Item,
}

/// How a page lays out its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    /// The kit rows, scrolled when they do not fit.
    Rows,
    /// Shorter rows, so that six rows with a line under most of them fit the panel.
    Short,
    /// The local clock above the rows.
    Clock,
}

pub(crate) struct Menu {
    pub title: Msg,
    pub layout: Layout,
    pub rows: &'static [Row],
}

const fn door(label: Msg, d: Door) -> Row {
    Row { label, item: Item::Door(d) }
}
const fn value(label: Msg, v: ContextValue) -> Row {
    Row { label, item: Item::Value(v) }
}
const fn toggle(label: Msg, t: ContextToggle) -> Row {
    Row { label, item: Item::Toggle(t) }
}
const fn act(label: Msg, a: Act) -> Row {
    Row { label, item: Item::Act(a) }
}
const fn info(label: Msg, i: Info) -> Row {
    Row { label, item: Item::Info(i) }
}

crate::screen::context_drawer::row_tables! { Menu;
pub(crate) static HUB = Menu {
    title: Msg::SettingsTitle,
    layout: Layout::Rows,
    rows: &[
        door(Msg::SettingsRide, Door::Ride),
        door(Msg::SettingsDisplay, Door::Display),
        door(Msg::SettingsSound, Door::Sound),
        door(Msg::SettingsConnections, Door::Connections),
        door(Msg::SettingsPower, Door::Power),
        door(Msg::SettingsSystem, Door::System),
    ],
};

pub(crate) static RIDE = Menu {
    title: Msg::RideTitle,
    layout: Layout::Rows,
    rows: &[
        door(Msg::RideFields, Door::StatFields),
        value(Msg::RidePages, ContextValue::StatCycle),
        value(Msg::RideClimb, ContextValue::ClimbMode),
        value(Msg::RideWaypoints, ContextValue::WaypointMode),
        value(Msg::RideBikeType, ContextValue::BikeProfile),
        value(Msg::RideMaxHr, ContextValue::MaxHr),
        value(Msg::RideFtp, ContextValue::Ftp),
    ],
};

pub(crate) static DISPLAY = Menu {
    title: Msg::DisplayTitle,
    layout: Layout::Rows,
    rows: &[
        value(Msg::DisplayBrightness, ContextValue::Brightness),
        value(Msg::DisplayTheme, ContextValue::Theme),
        value(Msg::DisplayIdle, ContextValue::IdleReturn),
    ],
};

pub(crate) static SOUND = Menu {
    title: Msg::SoundTitle,
    layout: Layout::Rows,
    rows: &[value(Msg::SoundLevel, ContextValue::Sound), toggle(Msg::SoundKeyTones, ContextToggle::KeyTones)],
};

pub(crate) static CONNECTIONS = Menu {
    title: Msg::ConnectionsTitle,
    layout: Layout::Rows,
    // The sensors above the phone: they are the rows a rider comes back to.
    rows: &[
        toggle(Msg::BluetoothRadio, ContextToggle::BleEnabled),
        door(Msg::ConnectionsSensors, Door::Sensors),
        info(Msg::ConnectionsPhone, Info::PhoneStatus),
        door(Msg::ConnectionsPair, Door::PairPhone),
        act(Msg::BluetoothForget, Act::ForgetPhone),
    ],
};

pub(crate) static POWER = Menu {
    title: Msg::PowerTitle,
    layout: Layout::Rows,
    rows: &[value(Msg::PowerGpsFix, ContextValue::FixInterval), toggle(Msg::PowerPowerSave, ContextToggle::PowerSaver)],
};

pub(crate) static SYSTEM = Menu {
    title: Msg::SystemTitle,
    layout: Layout::Short,
    rows: &[
        value(Msg::SystemUnits, ContextValue::Units),
        door(Msg::SystemDatetime, Door::DateTime),
        door(Msg::SystemLanguage, Door::Language),
        door(Msg::SystemUpdate, Door::Firmware),
        door(Msg::SystemAbout, Door::About),
        door(Msg::ResetFactory, Door::Reset),
    ],
};

pub(crate) static DATETIME = Menu {
    title: Msg::DatetimeTitle,
    layout: Layout::Clock,
    rows: &[value(Msg::DatetimeOffset, ContextValue::UtcOffset)],
};

pub(crate) static FIRMWARE = Menu {
    title: Msg::FirmwareTitle,
    layout: Layout::Rows,
    rows: &[
        act(Msg::FirmwareInstallUpdate, Act::InstallUpdate),
        info(Msg::FirmwareVersion, Info::FwVersion),
        info(Msg::FirmwareMap, Info::Map),
        info(Msg::FirmwareCardFree, Info::CardFree),
    ],
};

}

impl Item {
    /// Whether the row is on the page at all. The phone's Forget row is drawn only while there is a
    /// bond to drop, the pairing code's door only on a platform that bonds while the radio is on and
    /// no phone is paired, the Sound door only on a platform that can make a sound, and the Reset
    /// door only while no ride records, because the setup it opens has no way to the ride.
    fn shown(self, f: &ContextFacts) -> bool {
        let state = f.state;
        match self {
            Item::Act(Act::ForgetPhone) => state.bond_status.can_forget(state.device.ble_paired),
            Item::Door(Door::PairPhone) => {
                state.bonding && state.device.ble_link != BleLink::Off && !state.device.ble_paired
            }
            Item::Door(Door::Sound) => state.sound_available,
            Item::Door(Door::Reset) => !f.recording,
            _ => true,
        }
    }

    /// Whether the cursor can land on the row.
    fn selectable(self) -> bool {
        !matches!(self, Item::Info(_))
    }

    /// Whether the row acts right now. An inert row draws recessed.
    fn live(self, f: &ContextFacts) -> bool {
        match self {
            Item::Act(Act::InstallUpdate) => !f.recording,
            _ => true,
        }
    }

    fn two_lines(self) -> bool {
        match self {
            Item::Door(d) => matches!(d, Door::Sensors | Door::DateTime | Door::Language | Door::Firmware),
            Item::Value(_) | Item::Info(_) => true,
            Item::Act(Act::InstallUpdate) => true,
            Item::Toggle(t) => t.stated(),
            Item::Act(Act::ForgetPhone) => false,
        }
    }

    fn height(self, layout: Layout) -> i32 {
        match (layout, self.two_lines()) {
            (Layout::Short, true) => 44,
            (Layout::Short, false) => 34,
            (_, two) => rows::row_height(two),
        }
    }

    /// The icon before the row's label, on the pages that show one.
    fn icon(self, lang: crate::settings::Language) -> Option<Icon> {
        Some(match self {
            Item::Door(Door::Ride) => Icon::Bike,
            Item::Door(Door::Display) => Icon::Screen,
            Item::Door(Door::Sound) => Icon::Speaker,
            Item::Door(Door::Connections) => Icon::Bluetooth,
            Item::Door(Door::Power) => Icon::Bolt,
            Item::Door(Door::System) => Icon::Wrench,
            Item::Value(ContextValue::Units) => Icon::Ruler,
            Item::Door(Door::DateTime) => Icon::Clock,
            Item::Door(Door::Language) => Icon::Flag(lang),
            Item::Door(Door::Firmware) => Icon::Chip,
            Item::Door(Door::About) => Icon::Info,
            Item::Door(Door::Reset) => Icon::Reset,
            _ => return None,
        })
    }
}

impl ContextToggle {
    /// Whether the switch states On or Off under its name. The Bluetooth switch of Connections
    /// does not.
    fn stated(self) -> bool {
        self != ContextToggle::BleEnabled
    }
}

/// One settings page: its table and the cursor. The cursor indexes the table, and is resolved onto
/// a selectable row that is shown before it is read, so a row that disappears under it (the Forget
/// row after a completed forget) moves it to a neighbour.
pub struct SettingsPage {
    menu: &'static Menu,
    selected: usize,
}

impl core::fmt::Debug for SettingsPage {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SettingsPage({}, row {})", t(self.menu.title, crate::settings::Language::En), self.selected)
    }
}

impl SettingsPage {
    pub(crate) fn new(menu: &'static Menu) -> Self {
        let selected = menu.rows.iter().position(|r| r.item.selectable()).unwrap_or(0);
        SettingsPage { menu, selected }
    }

    pub fn hub() -> Self {
        Self::new(&HUB)
    }

    /// The cursor, on a row that is shown and selectable. Walks forward, then wraps, so a hidden
    /// row under the cursor yields to the next one.
    fn resolved(&self, f: &ContextFacts) -> usize {
        let rows = self.menu.rows;
        let ok = |i: usize| rows[i].item.shown(f) && rows[i].item.selectable();
        (0..rows.len()).map(|k| (self.selected + k) % rows.len()).find(|&i| ok(i)).unwrap_or(self.selected)
    }

    /// Move the cursor `n` selectable shown rows, wrapping at both ends.
    fn step(&mut self, n: i32, f: &ContextFacts) {
        let rows = self.menu.rows;
        let len = rows.len() as i32;
        let dir = n.signum();
        let mut i = self.resolved(f) as i32;
        for _ in 0..n.unsigned_abs() {
            // Step at least one row, then on to the next selectable shown row, at most one lap.
            for _ in 0..len {
                i = (i + dir).rem_euclid(len);
                let item = rows[i as usize].item;
                if item.selectable() && item.shown(f) {
                    break;
                }
            }
        }
        self.selected = i as usize;
    }

    /// True while the cursor is on a guarded act, so its hold fill draws.
    pub(crate) fn selection_is_guarded(&self, f: &ContextFacts) -> bool {
        matches!(self.menu.rows[self.resolved(f)].item, Item::Act(Act::ForgetPhone))
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let facts = cx.context_facts();
        let row = &self.menu.rows[self.resolved(&facts)];
        let live = row.item.live(&facts);
        match g {
            Gesture::Step(n) => {
                self.step(n, &facts);
                Transition::None
            }
            Gesture::Press => match row.item {
                Item::Door(d) => Transition::Push(d.open(cx)),
                Item::Value(v) => Transition::Push(Screen::ContextDrawer(ContextDrawerScreen::editor(
                    v,
                    row.label,
                    &cx.context_facts(),
                ))),
                Item::Toggle(t) => {
                    t.flip(cx);
                    Transition::None
                }
                Item::Act(Act::InstallUpdate) if live => {
                    cx.dfu.admit_intent(crate::dfu::DfuIntent::ScanRequested);
                    Transition::Push(Screen::DfuCheck(super::super::DfuCheckScreen::new()))
                }
                Item::Act(_) | Item::Info(_) => Transition::None,
            },
            // The completed hold is the confirmation. The host does the removal.
            Gesture::Hold if row.item == Item::Act(Act::ForgetPhone) => {
                cx.state.ble_forget_requested = true;
                Transition::None
            }
            Gesture::Back => Transition::Pop,
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    /// The rows on the panel, each as its table index, top and height; the cursor's place among
    /// the shown rows, their count, and the place of the first row on the panel. The phone's status and its buttons sit at the foot
    /// of the page, the buttons stacked up from the bottom, so a lone button keeps its place
    /// whether it pairs or forgets.
    #[allow(clippy::type_complexity)] // one layout pass, read by the draw and a test
    fn placed(&self, f: &ContextFacts, h: i32) -> (heapless::Vec<(usize, i32, i32), 8>, usize, usize, usize) {
        let rows = self.menu.rows;
        let shown: heapless::Vec<usize, 8> = (0..rows.len()).filter(|&i| rows[i].item.shown(f)).collect();
        let heights: heapless::Vec<i32, 8> = shown.iter().map(|&i| rows[i].item.height(self.menu.layout)).collect();
        let sel_pos = shown.iter().position(|&i| i == self.resolved(f)).unwrap_or(0);
        let top = if self.menu.layout == Layout::Clock { super::clock::ROWS_TOP } else { LIST_TOP };
        let (first, end) = rows::window_by_height(&heights, sel_pos, h - top - 6);
        let phone_button = |i: usize| matches!(rows[i].item, Item::Door(Door::PairPhone) | Item::Act(Act::ForgetPhone));
        let buttons = shown[first..end].iter().filter(|&&i| phone_button(i)).count() as i32;
        let top_button = h - 20 - ROW_ONE - (buttons - 1).max(0) * (ROW_ONE + ROW_GAP);
        let mut y = top;
        let mut placed = heapless::Vec::new();
        for k in first..end {
            let i = shown[k];
            if rows[i].item == Item::Info(Info::PhoneStatus) {
                y = (top_button - 66).max(y + 14);
            } else if phone_button(i) {
                y = y.max(top_button);
            }
            let _ = placed.push((i, y, heights[k]));
            y += heights[k] + ROW_GAP;
        }
        (placed, sel_pos, shown.len(), first)
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        let facts = rx.context_facts();
        let selected = self.resolved(&facts);
        let (placed, sel_pos, count, first) = self.placed(&facts, h);
        list_frame(cv, w, h, rx.t(self.menu.title), sel_pos + 1, count, placed.len());
        if self.menu.layout == Layout::Clock {
            super::clock::draw(cv, rx);
        }

        for &(i, y, height) in &placed {
            let row = &self.menu.rows[i];
            let area = rows::row_rect(y, w, height);
            let is_selected = i == selected;
            let live = row.item.live(&facts);
            let label = rx.t(row.label);
            let mut buf = heapless::String::<24>::new();
            if let Some(icon) = row.item.icon(rx.settings.language) {
                let line2 = match row.item {
                    Item::Door(d) => d.hint(rx, &mut buf).map(|l| l.text),
                    Item::Value(v) => Some(v.choice_label(v.committed(&facts), rx, &mut buf)),
                    _ => None,
                };
                rows::icon_nav_row(cv, area, icon, label, line2, is_selected);
                continue;
            }
            match row.item {
                Item::Value(ContextValue::UtcOffset) => {
                    let text =
                        ContextValue::UtcOffset.choice_label(ContextValue::UtcOffset.committed(&facts), rx, &mut buf);
                    super::clock::offset_row(cv, area, text, label, is_selected);
                }
                // Pair phone starts the pairing, so it is a button.
                Item::Door(Door::PairPhone) => {
                    rows::action_row(cv, area, label, None, is_selected, true, Guard::Press, 0.0)
                }
                Item::Door(d) => rows::nav_row(cv, area, label, d.hint(rx, &mut buf), is_selected, live, true),
                Item::Value(v) => {
                    let text = v.choice_label(v.committed(&facts), rx, &mut buf);
                    rows::nav_row(cv, area, label, Some(Line2::text(text)), is_selected, live, true);
                }
                Item::Toggle(tg) => {
                    let on = tg.read(&facts);
                    let state = tg.stated().then(|| rx.t(if on { Msg::SwitchOn } else { Msg::SwitchOff }));
                    rows::switch_row(cv, area, label, state, on, is_selected)
                }
                Item::Act(a) => {
                    let hint = (a == Act::InstallUpdate && !live).then(|| rx.t(Msg::FirmwareRecording));
                    // Forgetting the phone drops its bond, so the hold fills red.
                    let guard = if a == Act::ForgetPhone { Guard::HoldLoses } else { Guard::Press };
                    rows::action_row(cv, area, label, hint, is_selected, live, guard, rx.hold_progress);
                }
                Item::Info(Info::PhoneStatus) => {
                    cv.hline(ROW_X + 2, y - 10, w - 2 * ROW_X - 4, palette::RULE);
                    let label = if facts.state.device.ble_paired { rx.t(Msg::ConnectionsPairedPhone) } else { label };
                    // The status has no face, so its line may run on to the frame.
                    let area = rect(ROW_X, y, w - ROW_X - 8, height);
                    rows::info_row(cv, area, label, Line2::text(Info::PhoneStatus.text(rx, &mut buf)));
                }
                Item::Info(i) => rows::info_row(cv, area, label, Line2::text(i.text(rx, &mut buf))),
            }
        }
        scrollbar(cv, w - 8, LIST_TOP, h - LIST_TOP - 6, count, first, placed.len());
    }
}

impl Door {
    fn open(self, cx: &mut Ctx) -> Screen {
        match self {
            Door::Ride => Screen::Ride(SettingsPage::new(&RIDE)),
            Door::Display => Screen::Display(SettingsPage::new(&DISPLAY)),
            Door::Sound => Screen::Sound(SettingsPage::new(&SOUND)),
            Door::Connections => Screen::Connections(SettingsPage::new(&CONNECTIONS)),
            Door::Power => Screen::Power(SettingsPage::new(&POWER)),
            Door::System => Screen::System(SettingsPage::new(&SYSTEM)),
            Door::StatFields => Screen::StatFields(super::StatFieldsScreen::new()),
            Door::Sensors => Screen::Sensors(super::SensorsScreen::new()),
            Door::DateTime => Screen::DateTime(SettingsPage::new(&DATETIME)),
            Door::Language => Screen::Language(super::LanguageScreen::new(cx.settings.language)),
            Door::Firmware => {
                // The Firmware page shows the free space, so start the card scan on entry.
                cx.storage.admit_intent(crate::device_core::storage_info::StorageInfoIntent::RefreshRequested);
                Screen::Firmware(SettingsPage::new(&FIRMWARE))
            }
            Door::About => Screen::About(super::AboutScreen::new()),
            Door::Reset => Screen::Reset(super::ResetScreen::new()),
            Door::PairPhone => Screen::PairPhone(crate::screen::PairPhoneScreen),
        }
    }

    /// The line under a door's label: what is behind it, when that is worth a glance.
    fn hint<'a>(self, rx: &'a Render, buf: &'a mut heapless::String<24>) -> Option<Line2<'a>> {
        let lang = rx.settings.language;
        match self {
            Door::Language => Some(Line2::text(lang.name())),
            Door::Firmware => Some(Line2::text(if rx.fw_version.is_empty() { "--" } else { rx.fw_version })),
            Door::DateTime => {
                // Day, month, time: 13 cells at most, which clears the chevron column in every
                // language.
                let local = rx.settings.local_clock();
                let _ = write!(
                    buf,
                    "{} {} {:02}:{:02}",
                    local.day,
                    crate::settings::month_name(local, lang),
                    local.hour,
                    local.minute
                );
                Some(Line2::text(buf.as_str()))
            }
            Door::Sensors => {
                if !rx.settings.saved_sensors.iter().any(|s| s.present) {
                    return Some(Line2::text(rx.t(Msg::ConnectionsNoneSaved)));
                }
                let connected = rx.sensor_status.iter().filter(|s| s.phase == SensorPhase::Connected).count();
                let _ = write!(buf, "{connected} {}", rx.t(Msg::ConnectionsConnected));
                Some(Line2::text(buf.as_str()))
            }
            _ => None,
        }
    }
}

impl Info {
    fn text<'a>(self, rx: &'a Render, buf: &'a mut heapless::String<24>) -> &'a str {
        let s = rx.settings;
        match self {
            Info::PhoneStatus => {
                let device = rx.state.device;
                match rx.state.bond_status {
                    BondStatus::Pending => rx.t(Msg::BluetoothRemoving),
                    BondStatus::Failed(_) => rx.t(Msg::BluetoothRemoveFailed),
                    BondStatus::RestartRequired => rx.t(Msg::BluetoothRestart),
                    // The switch decides `Off`, so the line flips with it and does not wait for
                    // the radio to wind down.
                    _ if !s.ble_enabled || device.ble_link == BleLink::Off => rx.t(Msg::BluetoothOff),
                    _ if !device.ble_paired => rx.t(Msg::ConnectionsNotPaired),
                    _ if device.ble_link == BleLink::Connected => rx.t(Msg::BluetoothConnected),
                    _ => rx.t(Msg::BluetoothWaiting),
                }
            }
            Info::FwVersion => {
                if rx.fw_version.is_empty() {
                    "--"
                } else {
                    rx.fw_version
                }
            }
            Info::Map => {
                if rx.map_name.is_empty() {
                    "--"
                } else {
                    let _ = write!(buf, "{} \u{00b7} v{}", rx.map_name, rx.map_obcm_version);
                    buf.as_str()
                }
            }
            Info::CardFree => match rx.card_free_bytes {
                Some(bytes) => {
                    let mut short = heapless::String::<16>::new();
                    super::super::vocab::fmt::write_bytes_short(&mut short, bytes);
                    let _ = buf.push_str(&short);
                    buf.as_str()
                }
                None => "--",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, DfuAction};
    use crate::screen::test_ctx;
    use crate::settings::{ClimbMode, Language, Units};
    use crate::{AppState, Mode, Settings};

    fn run(scr: &mut SettingsPage, st: &mut AppState, s: &mut Settings, g: Gesture) -> Transition {
        let mut act = Activity::new(Mode::Idle);
        let mut cx = test_ctx(st, &mut act, s);
        scr.handle(g, &mut cx)
    }

    fn world() -> (AppState, Settings) {
        (AppState::new(0, 0, 1.0), Settings::default())
    }

    fn facts<'a>(state: &'a AppState, settings: &'a Settings) -> ContextFacts<'a> {
        const IDLE: crate::navigator::RouteState = crate::navigator::RouteState::new();
        ContextFacts { state, navigation: &IDLE, settings, recording: false }
    }

    #[test]
    fn settings_rows_do_not_repeat_context_controls() {
        use crate::screen::context_drawer::{ContextAction, TABLES as CONTEXT_TABLES};

        for menu in TABLES {
            for row in menu.rows {
                for context in CONTEXT_TABLES.iter().flat_map(|menu| menu.rows) {
                    assert_ne!(
                        row.label as usize, context.label as usize,
                        "a context label also appears on a settings page"
                    );
                    match (row.item, context.action) {
                        // Both surfaces open the same rider-selected bike profile editor.
                        (Item::Value(ContextValue::BikeProfile), ContextAction::Edit(ContextValue::BikeProfile)) => {}
                        (Item::Value(value), ContextAction::Edit(context_value)) => {
                            assert_ne!(value, context_value, "a value has a context and a settings home");
                        }
                        (Item::Toggle(toggle), ContextAction::Toggle(context_toggle)) => {
                            assert_ne!(toggle, context_toggle, "a switch has a context and a settings home");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// The Reset door hides while a ride records, because the setup it opens has no way back to
    /// the ride. The cursor wraps from the first row onto the last one shown.
    #[test]
    fn the_reset_door_hides_while_a_ride_records() {
        let (mut st, mut s) = world();
        let mut act = Activity::new(Mode::Idle);
        let mut recorder = crate::RecorderMachine::new();
        let mut cx = Ctx { recorder: &mut recorder, ..test_ctx(&mut st, &mut act, &mut s) };
        let last = |cx: &mut Ctx| {
            let mut system = SettingsPage::new(&SYSTEM);
            system.handle(Gesture::Step(-1), cx);
            system.handle(Gesture::Press, cx)
        };
        assert!(matches!(last(&mut cx), Transition::Push(Screen::Reset(_))));
        cx.recorder.test_open();
        assert!(matches!(last(&mut cx), Transition::Push(Screen::About(_))));
    }

    #[test]
    fn every_hub_door_opens_its_page_and_the_tables_fit_a_page() {
        let (mut st, mut s) = world();
        let mut hub = SettingsPage::hub();
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Ride(_))));
        run(&mut hub, &mut st, &mut s, Gesture::Step(1));
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Display(_))));
        run(&mut hub, &mut st, &mut s, Gesture::Step(1));
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Connections(_))));
        run(&mut hub, &mut st, &mut s, Gesture::Step(1));
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Power(_))));
        run(&mut hub, &mut st, &mut s, Gesture::Step(1));
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::System(_))));
        run(&mut hub, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(hub.selected, 0, "the cursor wraps");
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Back), Transition::Pop));

        st.sound_available = true;
        run(&mut hub, &mut st, &mut s, Gesture::Step(2));
        assert!(matches!(run(&mut hub, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Sound(_))));

        for menu in TABLES {
            assert!(menu.rows.len() <= 8, "a page's rows fit the draw's window vectors");
            assert!(menu.rows.iter().any(|r| r.item.selectable()), "a page has a row to land on");
        }
    }

    #[test]
    fn a_value_row_opens_the_editor_sheet_and_a_switch_flips_in_place() {
        let (mut st, mut s) = world();
        let mut ride = SettingsPage::new(&RIDE);
        run(&mut ride, &mut st, &mut s, Gesture::Step(2));
        let t = run(&mut ride, &mut st, &mut s, Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::ContextDrawer(_))), "the Climb row opens its editor as a sheet");
        assert_eq!(s.climb_mode, ClimbMode::Auto, "opening commits nothing");

        let mut power = SettingsPage::new(&POWER);
        run(&mut power, &mut st, &mut s, Gesture::Step(1));
        assert!(matches!(run(&mut power, &mut st, &mut s, Gesture::Press), Transition::None));
        assert!(s.power_saver, "press flips the switch");

        let mut system = SettingsPage::new(&SYSTEM);
        assert!(matches!(
            run(&mut system, &mut st, &mut s, Gesture::Press),
            Transition::Push(Screen::ContextDrawer(_))
        ));
        assert_eq!(s.units, Units::Metric);
        run(&mut system, &mut st, &mut s, Gesture::Step(2));
        s.language = Language::Fr;
        assert!(matches!(run(&mut system, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::Language(_))));
    }

    /// A forget that fails leaves no bond but a Forget row to retry with: both phone buttons show,
    /// and each has its own place.
    #[test]
    fn the_two_phone_buttons_stack_when_both_show() {
        let (mut st, s) = world();
        st.bond_status = BondStatus::Failed(crate::ble::BondError::HostKeysRemoveFailed);
        let conn = SettingsPage::new(&CONNECTIONS);
        let (placed, ..) = conn.placed(&facts(&st, &s), 320);
        let top = |item| placed.iter().find(|&&(i, ..)| CONNECTIONS.rows[i].item == item).map(|&(_, y, _)| y);
        let pair = top(Item::Door(Door::PairPhone)).expect("Pair phone shows");
        let forget = top(Item::Act(Act::ForgetPhone)).expect("Forget phone shows");
        assert!((pair - forget).abs() >= ROW_ONE, "the buttons overlap: {pair} and {forget}");
        assert!(placed.iter().all(|&(_, y, h)| y + h <= 320 - 6), "a row runs past the frame");
    }

    #[test]
    fn the_cursor_skips_info_rows_and_the_phone_rows_come_and_go() {
        let (mut st, mut s) = world();
        let mut conn = SettingsPage::new(&CONNECTIONS);
        assert_eq!(conn.selected, 0, "starts on the Bluetooth switch");
        run(&mut conn, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(conn.selected, 1, "→ Sensors");
        run(&mut conn, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(conn.selected, 3, "unpaired: past the info row to the pairing code");
        assert!(matches!(run(&mut conn, &mut st, &mut s, Gesture::Press), Transition::Push(Screen::PairPhone(_))));
        run(&mut conn, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(conn.selected, 0, "the hidden Forget row is skipped, so it wraps");
        run(&mut conn, &mut st, &mut s, Gesture::Hold);
        assert!(!st.ble_forget_requested, "unpaired: a hold does nothing");

        st.device.ble_link = BleLink::Off;
        run(&mut conn, &mut st, &mut s, Gesture::Step(-1));
        assert_eq!(conn.selected, 1, "with the radio off, no code is offered");
        st.device.ble_link = BleLink::Advertising;
        st.bonding = false;
        run(&mut conn, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(conn.selected, 0, "a platform that does not bond offers no code");
        run(&mut conn, &mut st, &mut s, Gesture::Step(-1));
        st.bonding = true;

        st.device.ble_paired = true;
        run(&mut conn, &mut st, &mut s, Gesture::Step(1));
        assert_eq!(conn.selected, 4, "paired: the Forget row replaces the pairing code's");
        assert!(conn.selection_is_guarded(&facts(&st, &s)));
        run(&mut conn, &mut st, &mut s, Gesture::Press);
        assert!(!st.ble_forget_requested, "a plain press never forgets");
        run(&mut conn, &mut st, &mut s, Gesture::Hold);
        assert!(st.ble_forget_requested, "the completed hold records the forget request");

        st.device.ble_paired = false;
        assert_eq!(conn.resolved(&facts(&st, &s)), 0, "the row under the cursor vanished: it moves on");
        assert!(!conn.selection_is_guarded(&facts(&st, &s)));
    }

    /// Every page label clears its right-hand column on the 240 px panel in every language, in
    /// Body or in the Label cut the row falls back to, and none needs a second line for itself.
    #[test]
    fn every_page_label_fits_its_column_in_every_language() {
        use obc_render::text::{text_width, Font};
        let area_w = 240 - 2 * rows::ROW_X;
        for lang in Language::ALL {
            for menu in TABLES {
                for row in menu.rows {
                    let label = t(row.label, lang);
                    assert!(
                        !label.contains('\n'),
                        "{lang:?}: page label {label:?} breaks lines; a page row states a value there"
                    );
                    let room = match row.item {
                        _ if row.item.icon(lang).is_some() => rows::ICON_LABEL_ROOM,
                        Item::Toggle(_) => area_w - 10 - 58,
                        Item::Door(_) | Item::Value(_) => area_w - 10 - 28,
                        Item::Act(_) | Item::Info(_) => area_w - 10,
                    };
                    let lw = text_width(label, Font::Label) as i32;
                    assert!(lw <= room, "{lang:?}: page label {label:?} ({lw} px) overruns {room} px even in Label");
                }
            }
            // The UTC offset row's name, right of the six-cell offset and its divider: the row less
            // the 8 px inset, the offset, 16 px around the divider and the 6 px right inset.
            let lw = text_width(t(Msg::DatetimeOffset, lang), Font::Caption) as i32;
            let room = area_w - 8 - 6 * 12 - 16 - 6;
            assert!(lw <= room, "{lang:?}: the UTC offset row's name ({lw} px) overruns {room} px");
            // The phone's label once paired and its waiting status, on the phone's wider row.
            for msg in [Msg::ConnectionsPairedPhone, Msg::BluetoothWaiting] {
                let lw = text_width(t(msg, lang), Font::Label) as i32;
                assert!(lw <= area_w - 10 + 6, "{lang:?}: {:?} overruns the phone's row", t(msg, lang));
            }
            // The fixed second lines that are copy rather than data: the fix status on an info
            // row, and the empty sensors hint under a door.
            for (msg, room) in [(Msg::DatetimeSearching, area_w - 10), (Msg::ConnectionsNoneSaved, area_w - 10 - 28)] {
                let lw = text_width(t(msg, lang), Font::Label) as i32;
                assert!(lw <= room, "{lang:?}: {:?} overruns its row", t(msg, lang));
            }
        }
    }

    fn drained_dfu(dfu: &mut crate::dfu::DfuState) -> Option<DfuAction> {
        dfu.next_effect().map(|effect| match effect {
            crate::dfu::DfuEffect::Scan { .. } => DfuAction::Scan,
            crate::dfu::DfuEffect::ArmInstall { .. } => DfuAction::Install,
        })
    }

    #[test]
    fn install_update_posts_a_scan_unless_a_ride_records() {
        let (mut st, mut s) = world();
        let mut act = Activity::new(Mode::Idle);
        let mut rec = crate::RecorderMachine::new();
        let mut dfu = crate::dfu::DfuState::new();
        let mut fw = SettingsPage::new(&FIRMWARE);
        let t = {
            let mut cx = Ctx { dfu: &mut dfu, recorder: &mut rec, ..test_ctx(&mut st, &mut act, &mut s) };
            fw.handle(Gesture::Press, &mut cx)
        };
        assert!(matches!(t, Transition::Push(Screen::DfuCheck(_))), "opens the scan wait");
        assert_eq!(drained_dfu(&mut dfu), Some(DfuAction::Scan), "and posts a Scan request");

        rec.test_open();
        let t = {
            let mut cx = Ctx { dfu: &mut dfu, recorder: &mut rec, ..test_ctx(&mut st, &mut act, &mut s) };
            fw.handle(Gesture::Press, &mut cx)
        };
        assert!(matches!(t, Transition::None), "disabled while recording");
        assert_eq!(drained_dfu(&mut dfu), None, "and nothing is posted");
    }

    #[test]
    fn opening_firmware_arms_the_free_space_measurement() {
        let (mut st, mut s) = world();
        let mut act = Activity::new(Mode::Idle);
        let mut storage = crate::device_core::storage_info::StorageInfo::new();
        let mut system = SettingsPage::new(&SYSTEM);
        let t = {
            let mut cx = Ctx { storage: &mut storage, ..test_ctx(&mut st, &mut act, &mut s) };
            system.handle(Gesture::Step(3), &mut cx);
            system.handle(Gesture::Press, &mut cx)
        };
        assert!(matches!(t, Transition::Push(Screen::Firmware(_))));
        assert!(storage.next_effect().is_some(), "opening Firmware arms the free-space measurement");
    }
}
