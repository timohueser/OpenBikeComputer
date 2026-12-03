//! The screens of the firmware-update flow, reached from the Firmware page. Each is a static card
//! through the normal screen stack: the two waits, the install confirm, the terminal "Installing
//! update" card, the error card, and the two one-time boot-outcome cards.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::card_scheduler::CardPermit;
use crate::dfu::{DfuFailure, DfuInstallError, DfuScanError, DfuScanReport, Version};
use crate::input::Gesture;
use crate::Msg;

use super::vocab::art;
use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::{self, at_cap, card_check, card_triangle, title_frame, WrappedLines, TITLE_BAR_H};
use super::vocab::foot::{foot, Part};
use super::vocab::rows::{draw_guarded_rows, Guard, GuardedRowsGeometry, MenuItem, ROW_X};
use super::vocab::spinner::Spinner;
use super::{palette, Ctx, Render, Screen, ScreenTick, Transition};

/// The pitch of the Label lines on the cards.
const LINE: i32 = 22;
/// The gap under the lowest button.
const BOTTOM: i32 = 15;
/// The side inset of the centred copy.
const INSET: i32 = 12;

/// Draw a DFU wait screen: the title bar, the caption that names what the board is doing, and the
/// spinner needle on its dial.
fn wait_card(cv: &mut impl Surface, rx: &Render, spin: &Spinner, caption: &str) {
    let (w, h) = (rx.w, rx.h);
    title_frame(cv, w, h, rx.t(Msg::DfuTitle), "");
    cv.text(caption, Point::new(w / 2, TITLE_BAR_H + 32), Font::Label, TextAlign::Center, palette::INK);
    art::compass_dial(cv, Point::new(w / 2, h / 2));
    spin.draw_needle(cv, w, h);
}

/// The scan wait: the spinner under "Checking update" until the board answers. Back cancels; a
/// later answer is then dropped.
#[derive(Debug, Default)]
pub struct DfuCheckScreen {
    spin: Spinner,
}

impl DfuCheckScreen {
    pub fn new() -> Self {
        DfuCheckScreen { spin: Spinner::default() }
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn tick_timers(&mut self, now_ms: u32, w: i32, h: i32) -> ScreenTick {
        self.spin.tick(now_ms, w, h)
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        wait_card(cv, rx, &self.spin, rx.t(Msg::DfuChecking));
        foot(cv, rx.w, rx.h, rx.settings.language, &[Part::Text(rx.t(Msg::ExitCancel)), Part::Back]);
    }
}

/// The two confirm buttons (Install / Cancel); neither is guarded.
const CONFIRM_GUARDS: [Guard; 2] = [Guard::Press; 2];
const INSTALL: usize = 0;
/// The left edge of the version table.
const TABLE_X: i32 = ROW_X + 3;
/// The height of a confirm button and the gap between the two.
const CONFIRM_H: i32 = 42;
const CONFIRM_GAP: i32 = 6;

/// The install confirm: the version table, the notes, and the Install / Cancel buttons.
#[derive(Debug)]
pub struct DfuConfirmScreen {
    report: DfuScanReport,
    actions: ActionRows,
}

impl DfuConfirmScreen {
    pub(crate) fn new(_permit: CardPermit, report: DfuScanReport) -> Self {
        DfuConfirmScreen { report, actions: ActionRows::new(0) }
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.actions.handle(g, &CONFIRM_GUARDS) {
            CardEvent::Activate(INSTALL) => {
                // Post the install one-shot; the board snapshots the rollback, arms, and reboots.
                cx.dfu.admit_intent(crate::dfu::DfuIntent::InstallRequested);
                Transition::Replace(Screen::DfuProgress(DfuProgressScreen::new()))
            }
            CardEvent::Activate(_) | CardEvent::Dismiss => Transition::Pop, // Cancel
            CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::DfuConfirmTitle), "");
        let cap = version_entry(cv, w, TITLE_BAR_H + 13, rx.t(Msg::DfuInstalled), &self.report.installed);
        let cap = version_entry(cv, w, cap, rx.t(Msg::DfuStaged), &self.report.staged);

        let buttons_top = h - BOTTOM - 2 * CONFIRM_H - CONFIRM_GAP;
        let mut notes: heapless::Vec<&str, 2> = heapless::Vec::new();
        if self.report.same_version() {
            let _ = notes.push(rx.t(Msg::DfuSameVersion));
        }
        if self.report.first_install {
            let _ = notes.push(rx.t(Msg::DfuNoUndo));
        }
        if !notes.is_empty() {
            // A note: a warning bar beside the dark lines, above the buttons and below the table.
            const PITCH: i32 = 18;
            let (x, room) = (ROW_X + 10, w - 2 * ROW_X - 10);
            let count: i32 = notes.iter().map(|note| line_count(note, room, Font::Caption)).sum();
            let bar_h = (count - 1) * PITCH + 15;
            let mut y = (buttons_top - 21 - bar_h).max(cap - 2);
            cv.fill(rect(ROW_X + 1, y, 3, bar_h), WARNING);
            for note in notes {
                let mut lines = WrappedLines::new(note, room, Font::Caption);
                while let Some(line) = lines.next() {
                    at_cap(cv, line, x, y, Font::Caption, TextAlign::Left, INK);
                    y += PITCH;
                }
            }
        }

        let geo = GuardedRowsGeometry::panel(w, buttons_top, CONFIRM_H, CONFIRM_GAP);
        let items = [
            MenuItem { label: rx.t(Msg::DfuInstall), guard: CONFIRM_GUARDS[0] },
            MenuItem { label: rx.t(Msg::ExitCancel), guard: CONFIRM_GUARDS[1] },
        ];
        self.actions.draw(cv, &items, rx.hold_progress, geo);
    }
}

/// Draw one entry of the version table, its caption's capitals at `cap`: the olive caption over
/// the version, which wraps when it is too wide. Returns the capitals' top of the next caption.
fn version_entry(cv: &mut impl Surface, w: i32, cap: i32, caption: &str, version: &Version) -> i32 {
    at_cap(cv, caption, TABLE_X, cap, Font::Caption, TextAlign::Left, palette::SUBTEXT);
    let mut cap = cap + 19;
    for line in version_lines(version, (w - 2 * TABLE_X) / Font::Label.char_width() as i32) {
        at_cap(cv, line, TABLE_X, cap, Font::Label, TextAlign::Left, palette::INK);
        cap += LINE;
    }
    cap + 8
}

/// A version cut into lines of at most `budget` chars. A git-describe tag has no spaces, so a line
/// breaks before its last hyphen that keeps it in the budget, else at the budget.
pub(crate) fn version_lines(version: &str, budget: i32) -> impl Iterator<Item = &str> {
    let budget = budget.max(1) as usize;
    let mut rest = version;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut cut = rest.char_indices().nth(budget).map_or(rest.len(), |(at, _)| at);
        if cut < rest.len() {
            if let Some((at, _)) = rest.char_indices().skip(1).take(budget).filter(|&(_, c)| c == '-').last() {
                cut = at;
            }
        }
        let (line, tail) = rest.split_at(cut);
        rest = tail;
        Some(line)
    })
}

/// The number of lines `text` wraps to in `room` px.
fn line_count(text: &str, room: i32, font: Font) -> i32 {
    let mut lines = WrappedLines::new(text, room, font);
    let mut n = 0;
    while lines.next().is_some() {
        n += 1;
    }
    n
}

/// The arming wait: the spinner under "Preparing update" while the board drains the install
/// one-shot. It ignores all input, because an arm cannot be cancelled.
#[derive(Debug, Default)]
pub struct DfuProgressScreen {
    spin: Spinner,
}

impl DfuProgressScreen {
    pub fn new() -> Self {
        DfuProgressScreen { spin: Spinner::default() }
    }

    pub fn handle(&mut self, _g: Gesture, _cx: &mut Ctx) -> Transition {
        Transition::None // the arm is irreversible; nothing to do but wait for the reboot
    }

    pub fn tick_timers(&mut self, now_ms: u32, w: i32, h: i32) -> ScreenTick {
        self.spin.tick(now_ms, w, h)
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        wait_card(cv, rx, &self.spin, rx.t(Msg::DfuPreparing));
    }
}

/// The last frame the app paints before the arm's warm reset. The bootloader does not draw, but it
/// keeps the COM wave alive, so the Memory-in-Pixel panel holds this frame through the whole flash.
/// Everything on the card is static: a spinner would freeze at the reset and read as a wedge.
#[derive(Debug)]
pub struct DfuInstallingScreen {
    _permit: CardPermit,
}

impl DfuInstallingScreen {
    pub(crate) fn new(_permit: CardPermit) -> Self {
        DfuInstallingScreen { _permit }
    }

    pub fn handle(&mut self, _g: Gesture, _cx: &mut Ctx) -> Transition {
        Transition::None // terminal: the reset is already on its way
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let width = w - 2 * INSET;
        title_frame(cv, w, h, rx.t(Msg::DfuTitle), "");
        let after_head = chrome::wrapped(cv, rx.t(Msg::DfuInstalling), w / 2, TITLE_BAR_H + 40, width, Font::Body, INK);
        let after_body =
            chrome::wrapped(cv, rx.t(Msg::DfuInstallingBody), w / 2, after_head + 16, width, Font::Label, INK);
        chrome::wrapped(cv, rx.t(Msg::DfuInstallingPower), w / 2, after_body + 12, width, Font::Label, WARNING);
    }
}

/// The height of the OK button of a notice.
const OK_H: i32 = 45;
/// From the top of a notice's glyph to the top of the first line under it.
const GLYPH_H: i32 = 58;

/// Draw a notice: the title, the warning triangle (or the check when `done`) over a body of
/// `body_h` px, the two centred together between the title bar and the OK button, and the OK
/// button. Returns the top of the body, which the caller draws.
fn notice(cv: &mut impl Surface, rx: &Render, title: Msg, done: bool, body_h: i32) -> i32 {
    let (w, h) = (rx.w, rx.h);
    title_frame(cv, w, h, rx.t(title), "");
    let ok_top = h - BOTTOM - OK_H;
    let top = (TITLE_BAR_H + ok_top - GLYPH_H - body_h) / 2;
    let c = Point::new(w / 2, top + 22);
    if done {
        card_check(cv, c, 24);
    } else {
        card_triangle(cv, c, 22);
    }
    let ok = [MenuItem { label: rx.t(Msg::ExitOk), guard: Guard::Press }];
    draw_guarded_rows(cv, &ok, 0, 0.0, GuardedRowsGeometry::panel(w, ok_top, OK_H, 0));
    top + GLYPH_H
}

/// Draw `text` in centred Label lines across the panel from `top`. Returns the top past them.
fn sentence(cv: &mut impl Surface, w: i32, text: &str, top: i32) -> i32 {
    let mut y = top;
    let mut lines = WrappedLines::new(text, w - 2 * INSET, Font::Label);
    while let Some(line) = lines.next() {
        cv.text(line, Point::new(w / 2, y), Font::Label, TextAlign::Center, palette::INK);
        y += LINE;
    }
    y
}

/// Draw `version` in centred Label lines from `top`.
fn centred_version(cv: &mut impl Surface, w: i32, version: &str, top: i32) {
    for (i, line) in version_lines(version, version_budget(w)).enumerate() {
        cv.text(line, Point::new(w / 2, top + i as i32 * LINE), Font::Label, TextAlign::Center, palette::INK);
    }
}

fn version_budget(w: i32) -> i32 {
    (w - 2 * INSET) / Font::Label.char_width() as i32
}

/// The height of `version` in centred Label lines.
fn version_h(w: i32, version: &str) -> i32 {
    version_lines(version, version_budget(w)).count() as i32 * LINE
}

/// Which half of the flow the error card reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DfuErrorReason {
    /// The staging scan rejected the staged package.
    Scan(DfuScanError),
    /// The install drain refused to arm, or the arm itself failed.
    Install(DfuInstallError),
}

/// The error card: a [`DfuErrorReason`] as plain copy, and OK. Select or Back dismisses it.
#[derive(Debug)]
pub struct DfuErrorScreen {
    reason: DfuErrorReason,
}

impl DfuErrorScreen {
    /// A scan rejection card.
    pub(crate) fn new(_permit: CardPermit, error: DfuScanError) -> Self {
        DfuErrorScreen { reason: DfuErrorReason::Scan(error) }
    }

    /// An install-drain failure card. A re-scan bucket normalises to a scan reason, so both paths
    /// share the scan copy.
    pub(crate) fn new_install(_permit: CardPermit, error: DfuInstallError) -> Self {
        let reason = match error {
            DfuInstallError::Scan(e) => DfuErrorReason::Scan(e),
            other => DfuErrorReason::Install(other),
        };
        DfuErrorScreen { reason }
    }

    pub fn reason(&self) -> DfuErrorReason {
        self.reason
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let scan_msg = |e: DfuScanError| match e {
            DfuScanError::NotFound => Msg::DfuNotFound,
            DfuScanError::Unreadable => Msg::DfuUnreadable,
            DfuScanError::Damaged => Msg::DfuDamaged,
            DfuScanError::TooLarge => Msg::DfuTooLarge,
            DfuScanError::Untrusted => Msg::DfuUntrusted,
        };
        let key = match self.reason {
            DfuErrorReason::Scan(e) => scan_msg(e),
            DfuErrorReason::Install(DfuInstallError::Scan(e)) => scan_msg(e),
            DfuErrorReason::Install(DfuInstallError::Recording) => Msg::DfuInstallRecording,
            DfuErrorReason::Install(DfuInstallError::NoCard) => Msg::DfuInstallNoCard,
            DfuErrorReason::Install(DfuInstallError::SnapshotFailed) => Msg::DfuInstallSnapshotFailed,
            DfuErrorReason::Install(DfuInstallError::StateWriteFailed) => Msg::DfuInstallStateWrite,
        };
        let text = rx.t(key);
        let w = rx.w;
        let top = notice(cv, rx, Msg::DfuTitle, false, line_count(text, w - 2 * INSET, Font::Label) * LINE);
        sentence(cv, w, text, top);
    }
}

/// The one-time "Updated to vX" card the first healthy boot after an update shows. Select or Back
/// dismisses it.
#[derive(Debug)]
pub struct DfuUpdatedScreen {
    version: Version,
}

impl DfuUpdatedScreen {
    pub(crate) fn new(_permit: CardPermit, version: &str) -> Self {
        DfuUpdatedScreen { version: crate::dfu::clamp(version) }
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        /// From the top of the Body line to the top of the version.
        const HEAD: i32 = 39;
        let w = rx.w;
        let top = notice(cv, rx, Msg::DfuUpdatedTitle, true, HEAD + version_h(w, &self.version));
        let at = Point::new(w / 2, top);
        cv.text(rx.t(Msg::DfuUpdated), at, Font::Body, TextAlign::Center, palette::INK);
        centred_version(cv, w, &self.version, top + HEAD);
    }
}

/// The one-time "UPDATE FAILED" card the first boot after a failed update shows. It carries the
/// [`DfuFailure`] verdict and, when the arm marker survived, the version of the update package.
/// Select or Back dismisses it.
#[derive(Debug)]
pub struct DfuFailedScreen {
    why: DfuFailure,
    staged: Option<Version>,
}

impl DfuFailedScreen {
    pub(crate) fn new(_permit: CardPermit, why: DfuFailure, staged: Option<&str>) -> Self {
        DfuFailedScreen { why, staged: staged.map(crate::dfu::clamp) }
    }

    pub fn why(&self) -> DfuFailure {
        self.why
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        /// From the end of the sentence to the top of the caption, and from there to the version.
        const GAP: i32 = 9;
        const CAPTION: i32 = 20;
        let w = rx.w;
        let msg = rx.t(match self.why {
            DfuFailure::NotStarted => Msg::DfuFailedNotStarted,
            DfuFailure::Reverted => Msg::DfuFailedReverted,
        });
        let package_h = self.staged.as_ref().map_or(0, |v| GAP + CAPTION + version_h(w, v));
        let body_h = line_count(msg, w - 2 * INSET, Font::Label) * LINE + package_h;
        let top = notice(cv, rx, Msg::DfuFailedTitle, false, body_h);
        let end = sentence(cv, w, msg, top);
        if let Some(v) = &self.staged {
            let at = Point::new(w / 2, end + GAP);
            cv.text(rx.t(Msg::DfuPackage), at, Font::Caption, TextAlign::Center, palette::SUBTEXT);
            centred_version(cv, w, v, end + GAP + CAPTION);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, DfuAction};
    use crate::card_scheduler::TEST_PERMIT as PERMIT;
    use crate::screen::test_ctx;
    use crate::settings::Settings;
    use crate::{AppState, Mode};

    fn report(installed: &str, staged: &str, first_install: bool) -> DfuScanReport {
        DfuScanReport::new(installed, staged, first_install)
    }

    /// Run a gesture and hand back the transition and the action the screen posted to the DFU domain.
    fn run(scr: &mut impl FnMut(&mut Ctx) -> Transition) -> (Transition, Option<DfuAction>) {
        let mut st = AppState::new(0, 0, 1.0);
        let mut act = Activity::new(Mode::Idle);
        let mut settings = Settings::default();
        let mut dfu = crate::dfu::DfuState::new();
        let t = {
            let mut cx = Ctx { dfu: &mut dfu, ..test_ctx(&mut st, &mut act, &mut settings) };
            scr(&mut cx)
        };
        (t, drained_dfu(&mut dfu))
    }

    /// The action the DFU domain is holding.
    fn drained_dfu(dfu: &mut crate::dfu::DfuState) -> Option<DfuAction> {
        dfu.next_effect().map(|effect| match effect {
            crate::dfu::DfuEffect::Scan { .. } => DfuAction::Scan,
            crate::dfu::DfuEffect::ArmInstall { .. } => DfuAction::Install,
        })
    }

    #[test]
    fn a_version_breaks_before_its_last_hyphen_that_fits() {
        let lines = |v: &'static str, budget| version_lines(v, budget).collect::<std::vec::Vec<_>>();
        assert_eq!(lines("v1.0.0-14-g0a1b2c3-dirty", 18), ["v1.0.0-14-g0a1b2c3", "-dirty"]);
        assert_eq!(lines("v1.0.0-14-g0a1b2c3-dirty", 16), ["v1.0.0-14", "-g0a1b2c3-dirty"]);
        assert_eq!(lines("0.1.0", 12), ["0.1.0"]);
        assert_eq!(lines("abcdefgh", 3), ["abc", "def", "gh"], "no hyphen: a cut at the budget");
    }

    #[test]
    fn same_version_is_exact_equality() {
        assert!(report("v1.0.0-0-gabc", "v1.0.0-0-gabc", false).same_version());
        assert!(!report("v1.0.0-0-gabc", "v1.1.0-0-gdef", false).same_version());
    }

    #[test]
    fn confirm_install_posts_and_shows_progress() {
        let mut scr = DfuConfirmScreen::new(PERMIT, report("v1", "v2", false));
        let (t, posted) = run(&mut |cx| scr.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Replace(Screen::DfuProgress(_))), "Install swaps to progress");
        assert_eq!(posted, Some(DfuAction::Install), "and arms via the install one-shot");
    }

    #[test]
    fn confirm_cancel_and_back_pop_without_arming() {
        let mut scr = DfuConfirmScreen::new(PERMIT, report("v1", "v2", false));
        let (_, _) = run(&mut |cx| scr.handle(Gesture::Step(1), cx));
        let (t, posted) = run(&mut |cx| scr.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Pop), "Cancel pops");
        assert_eq!(posted, None, "and arms nothing");

        let mut scr = DfuConfirmScreen::new(PERMIT, report("v1", "v2", false));
        let (t, posted) = run(&mut |cx| scr.handle(Gesture::Back, cx));
        assert!(matches!(t, Transition::Pop), "Back cancels");
        assert_eq!(posted, None);
    }

    #[test]
    fn error_card_dismisses() {
        let mut scr = DfuErrorScreen::new(PERMIT, DfuScanError::TooLarge);
        assert_eq!(scr.reason(), DfuErrorReason::Scan(DfuScanError::TooLarge));
        let (t, _) = run(&mut |cx| scr.handle(Gesture::Back, cx));
        assert!(matches!(t, Transition::Pop));

        let scr = DfuErrorScreen::new_install(PERMIT, DfuInstallError::Recording);
        assert_eq!(scr.reason(), DfuErrorReason::Install(DfuInstallError::Recording));

        let scr = DfuErrorScreen::new_install(PERMIT, DfuInstallError::Scan(DfuScanError::Damaged));
        assert_eq!(scr.reason(), DfuErrorReason::Scan(DfuScanError::Damaged));
    }

    #[test]
    fn toast_dismisses() {
        let mut scr = DfuUpdatedScreen::new(PERMIT, "v2.0.0-0-gccc");
        let (t, _) = run(&mut |cx| scr.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Pop));
    }

    #[test]
    fn check_wait_cancels_on_back() {
        let mut scr = DfuCheckScreen::new();
        let (t, _) = run(&mut |cx| scr.handle(Gesture::Back, cx));
        assert!(matches!(t, Transition::Pop));
    }
}
