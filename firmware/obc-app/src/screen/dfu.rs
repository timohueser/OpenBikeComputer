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
use super::vocab::chrome::{
    self, at_cap, card_check, card_triangle, fit_font, line_count, title_frame, WrappedLines, TITLE_BAR_H,
};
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

    /// The working cadence: the check reads the card between frames.
    pub fn tick_timers(&mut self, now_ms: u32, w: i32, h: i32) -> ScreenTick {
        self.spin.tick_working(now_ms, w, h)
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
        let mut notes: heapless::Vec<&str, 2> = heapless::Vec::new();
        if self.report.same_version() {
            let _ = notes.push(rx.t(Msg::DfuSameVersion));
        }
        if self.report.first_install {
            let _ = notes.push(rx.t(Msg::DfuNoUndo));
        }
        let note_lines = notes.iter().map(|note| line_count(note, note_room(w), Font::Caption)).sum();
        let versions = [self.report.installed.as_str(), self.report.staged.as_str()];
        let at = ConfirmLayout::new(w, h, versions, note_lines);

        let mut cap = TABLE_CAP;
        for (caption, version) in [Msg::DfuInstalled, Msg::DfuStaged].into_iter().zip(versions) {
            at_cap(cv, rx.t(caption), TABLE_X, cap, Font::Caption, TextAlign::Left, SUBTEXT);
            cap += VERSION_DY;
            let mut lines = WrappedLines::new(version, w - 2 * TABLE_X, at.font);
            while let Some(line) = lines.next() {
                at_cap(cv, line, TABLE_X, cap, at.font, TextAlign::Left, INK);
                cap += version_pitch(at.font);
            }
            cap += ENTRY_GAP;
        }

        if note_lines > 0 {
            // The notes: a warning bar beside the dark lines.
            let mut y = at.note_y;
            cv.fill(rect(ROW_X + 1, y, 3, note_bar_h(note_lines)), WARNING);
            for note in notes {
                let mut lines = WrappedLines::new(note, note_room(w), Font::Caption);
                while let Some(line) = lines.next() {
                    at_cap(cv, line, ROW_X + 10, y, Font::Caption, TextAlign::Left, INK);
                    y += NOTE_PITCH;
                }
            }
        }

        let geo = GuardedRowsGeometry::panel(w, at.buttons_top, CONFIRM_H, CONFIRM_GAP);
        let items = [
            MenuItem { label: rx.t(Msg::DfuInstall), guard: CONFIRM_GUARDS[0] },
            MenuItem { label: rx.t(Msg::ExitCancel), guard: CONFIRM_GUARDS[1] },
        ];
        self.actions.draw(cv, &items, rx.hold_progress, geo);
    }
}

/// The capitals' top of the first caption of the version table.
const TABLE_CAP: i32 = TITLE_BAR_H + 13;
/// From a caption's capitals to its version's, and from the last version line to the next caption.
const VERSION_DY: i32 = 19;
const ENTRY_GAP: i32 = 8;
/// The line pitch of the notes, and the least gap between the notes and the buttons.
const NOTE_PITCH: i32 = 18;
const NOTE_GAP: i32 = 6;
const fn note_room(w: i32) -> i32 {
    w - 2 * ROW_X - 10
}

fn version_pitch(font: Font) -> i32 {
    if font == Font::Label {
        LINE
    } else {
        NOTE_PITCH
    }
}

/// The height of the warning bar beside `lines` note lines.
fn note_bar_h(lines: i32) -> i32 {
    (lines - 1) * NOTE_PITCH + 15
}

/// Where the confirm puts its parts. The versions take the Label font, or the Caption font when
/// the notes would not fit between the table and the buttons. The notes sit 21 px above the
/// buttons when there is room, never over the table, and never on the buttons.
struct ConfirmLayout {
    font: Font,
    note_y: i32,
    buttons_top: i32,
}

impl ConfirmLayout {
    fn new(w: i32, h: i32, versions: [&str; 2], note_lines: i32) -> Self {
        let buttons_top = h - BOTTOM - 2 * CONFIRM_H - CONFIRM_GAP;
        let bar_h = if note_lines > 0 { note_bar_h(note_lines) } else { 0 };
        let table_end = |font: Font| {
            let lines: i32 = versions.iter().map(|v| line_count(v, w - 2 * TABLE_X, font)).sum();
            TABLE_CAP + 2 * (VERSION_DY + ENTRY_GAP) + lines * version_pitch(font) - 2
        };
        let font = if table_end(Font::Label) + bar_h <= buttons_top - NOTE_GAP { Font::Label } else { Font::Caption };
        let note_y = (buttons_top - 21 - bar_h).max(table_end(font)).min(buttons_top - NOTE_GAP - bar_h);
        ConfirmLayout { font, note_y, buttons_top }
    }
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
    let top = notice_top(h, body_h);
    let c = Point::new(w / 2, top + 22);
    if done {
        card_check(cv, c, 24);
    } else {
        card_triangle(cv, c, 22);
    }
    let ok = [MenuItem { label: rx.t(Msg::ExitOk), guard: Guard::Press }];
    draw_guarded_rows(cv, &ok, 0, 0.0, GuardedRowsGeometry::panel(w, h - BOTTOM - OK_H, OK_H, 0));
    top + GLYPH_H
}

/// The top of a notice's glyph: the glyph and a body of `body_h` px centred between the title bar
/// and the OK button, and clear of the title bar.
fn notice_top(h: i32, body_h: i32) -> i32 {
    ((TITLE_BAR_H + h - BOTTOM - OK_H - GLYPH_H - body_h) / 2).max(TITLE_BAR_H + 6)
}

/// Draw `text` in centred Label lines across the panel from `top`. Returns the top past them.
fn lines(cv: &mut impl Surface, w: i32, text: &str, top: i32) -> i32 {
    let mut y = top;
    let mut lines = WrappedLines::new(text, w - 2 * INSET, Font::Label);
    while let Some(line) = lines.next() {
        cv.text(line, Point::new(w / 2, y), Font::Label, TextAlign::Center, palette::INK);
        y += LINE;
    }
    y
}

/// The height of `text` in centred Label lines.
fn lines_h(w: i32, text: &str) -> i32 {
    line_count(text, w - 2 * INSET, Font::Label) * LINE
}

/// From the top of the Updated line to the top of the version.
const UPDATED_HEAD: i32 = 39;

/// The font of the Updated line: Body, or Label when Body is too wide.
fn updated_font(w: i32, text: &str) -> Font {
    fit_font(text, w - 2 * INSET, &[Font::Body, Font::Label])
}

/// The failed card's body: the sentence, then the package caption and its version.
const PACKAGE_GAP: i32 = 9;
const PACKAGE_CAPTION: i32 = 20;

fn failed_h(w: i32, msg: &str, staged: Option<&str>) -> i32 {
    lines_h(w, msg) + staged.map_or(0, |v| PACKAGE_GAP + PACKAGE_CAPTION + lines_h(w, v))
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
            DfuErrorReason::Install(DfuInstallError::NotKept) => Msg::DfuInstallNotKept,
        };
        let text = rx.t(key);
        let w = rx.w;
        let top = notice(cv, rx, Msg::DfuTitle, false, lines_h(w, text));
        lines(cv, w, text, top);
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
        let (w, head) = (rx.w, rx.t(Msg::DfuUpdated));
        let top = notice(cv, rx, Msg::DfuUpdatedTitle, true, UPDATED_HEAD + lines_h(w, &self.version));
        cv.text(head, Point::new(w / 2, top), updated_font(w, head), TextAlign::Center, palette::INK);
        lines(cv, w, &self.version, top + UPDATED_HEAD);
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
        let w = rx.w;
        let (title, msg) = match self.why {
            DfuFailure::NotStarted => (Msg::DfuFailedTitle, Msg::DfuFailedNotStarted),
            DfuFailure::Reverted => (Msg::DfuRevertedTitle, Msg::DfuFailedReverted),
        };
        let msg = rx.t(msg);
        let top = notice(cv, rx, title, false, failed_h(w, msg, self.staged.as_deref()));
        let end = lines(cv, w, msg, top);
        if let Some(v) = &self.staged {
            let at = Point::new(w / 2, end + PACKAGE_GAP);
            cv.text(rx.t(Msg::DfuPackage), at, Font::Caption, TextAlign::Center, palette::SUBTEXT);
            lines(cv, w, v, end + PACKAGE_GAP + PACKAGE_CAPTION);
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

    /// The notes of the confirm end above the buttons and below the table, in every language, with
    /// both notes and a tag that wraps in the Label font.
    #[test]
    fn the_confirm_notes_clear_the_table_and_the_buttons() {
        use crate::settings::Language;
        for lang in Language::ALL {
            let notes = [Msg::DfuSameVersion, Msg::DfuNoUndo]
                .map(|m| line_count(crate::t(m, lang), note_room(240), Font::Caption));
            for (tag, lines) in [("v0.9.0-14-gabcdef1", notes[0] + notes[1]), ("v1.0.0-14-g0a1b2c3-dirty", notes[1])] {
                let at = ConfirmLayout::new(240, 320, [tag, tag], lines);
                let table: i32 = TABLE_CAP
                    + 2 * (VERSION_DY + ENTRY_GAP)
                    + 2 * line_count(tag, 240 - 2 * TABLE_X, at.font) * version_pitch(at.font);
                assert!(at.note_y >= table - 2, "{lang:?} {tag}: the notes cover the table");
                assert!(at.note_y + note_bar_h(lines) <= at.buttons_top - NOTE_GAP, "{lang:?} {tag}: on the buttons");
            }
        }
    }

    /// A notice keeps its glyph clear of the title bar and its copy above the OK button, in every
    /// language, with the longest tag.
    #[test]
    fn a_notice_fits_between_the_title_and_the_button() {
        use crate::settings::Language;
        let tag = "v10.20.30-1400-g0a1b2c3d4-dirty";
        let ok_top = 320 - BOTTOM - OK_H;
        for lang in Language::ALL {
            let failed =
                [Msg::DfuFailedReverted, Msg::DfuFailedNotStarted].map(|m| failed_h(240, crate::t(m, lang), Some(tag)));
            let errors = [Msg::DfuTooLarge, Msg::DfuUntrusted, Msg::DfuInstallSnapshotFailed, Msg::DfuInstallRecording]
                .map(|m| lines_h(240, crate::t(m, lang)));
            for body_h in failed.into_iter().chain(errors).chain([UPDATED_HEAD + lines_h(240, tag)]) {
                let top = notice_top(320, body_h);
                assert!(top > TITLE_BAR_H + 4, "{lang:?}: the glyph touches the title bar");
                assert!(top + GLYPH_H + body_h <= ok_top, "{lang:?}: {body_h} px of copy runs onto OK");
            }
        }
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
