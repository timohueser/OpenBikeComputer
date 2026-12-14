//! Map-first comparison of a frozen, measured candidate. App owns the sequential planner work.
use super::{
    palette::*,
    vocab::{
        chrome::{at_cap, fit_font, title_frame, wrapped_aligned},
        foot::{foot, Part},
        rows,
    },
    Ctx, RenderFrame, Transition,
};
use crate::{
    easier::{Phase, State},
    navigator::ReviewStatus,
    Gesture, Msg,
};
use core::fmt::Write;
use embedded_graphics::prelude::*;
use obc_map_scene::BBox;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Canvas, Surface, Viewport,
};
use obc_route::easier::{Costs, Goal};
const NAMES: [Msg; 3] = [Msg::AssistantLessClimb, Msg::AssistantSmoother, Msg::AssistantShorter];
/// Top row of the opaque bottom panel.
const PANEL_TOP: i32 = 188;

#[derive(Clone, Copy, PartialEq)]
pub struct EasierScreen {
    current: Costs,
    next: Option<Costs>,
    bounds: BBox,
    progress_m: u32,
    goal: u8,
    ordinal: u8,
    count: u8,
    ready: bool,
    review: bool,
    saving: bool,
    unresolved: bool,
    phase: Phase,
    failure: Option<obc_route::NavError>,
}
impl EasierScreen {
    pub(crate) fn new() -> Self {
        let state = State::new();
        Self {
            current: state.current,
            next: None,
            bounds: state.bounds,
            progress_m: 0,
            goal: 0,
            ordinal: 0,
            count: 0,
            ready: false,
            review: false,
            saving: false,
            unresolved: false,
            phase: state.phase,
            failure: None,
        }
    }
    /// A finished comparison of an original with terrain, and with surface or not, for the
    /// copy-fit gate.
    #[cfg(test)]
    pub(crate) fn sample(phase: Phase, surface: bool) -> Self {
        let mut state = State::new();
        state.phase = phase;
        state.current.elevation_complete = true;
        state.current.surface_attributed = surface;
        let mut screen = Self::new();
        screen.update(&state, ReviewStatus::Idle);
        screen
    }
    pub(crate) fn update(&mut self, state: &State, status: ReviewStatus) -> bool {
        let before = *self;
        self.current = state.current;
        self.next = state.choices[state.selected as usize].map(|r| r.costs);
        self.bounds = state.bounds;
        self.progress_m = state.context.map_or(0, |c| c.progress_m);
        self.goal = state.selected;
        self.review = state.review;
        self.count = state.choices.iter().filter(|r| r.is_some()).count() as u8;
        self.ordinal = state.choices[..=state.selected as usize].iter().filter(|r| r.is_some()).count() as u8;
        self.ready = state.phase == Phase::Ready && status == ReviewStatus::Preview;
        self.saving = status == ReviewStatus::Saving;
        self.unresolved = status == ReviewStatus::Unresolved;
        self.phase = state.phase;
        self.failure = state.failure;
        *self != before
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        use crate::easier::Action;
        let action = match g {
            Gesture::Back if self.review => Action::LeaveReview,
            Gesture::Back => Action::Close,
            Gesture::Press if self.phase == Phase::Stale => Action::Retry,
            Gesture::Press if self.ready => Action::Confirm,
            Gesture::Step(n) if self.phase == Phase::Ready && !self.review => Action::Select(n),
            _ => return Transition::None,
        };
        cx.action = super::Action::Easier(action);
        if matches!(action, Action::Close) {
            Transition::Pop
        } else {
            Transition::None
        }
    }
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let units = rx.settings.units;
        if let Some(next) = self.next.filter(|_| self.review) {
            title_frame(cv, rx.w, rx.h, rx.t(NAMES[self.goal as usize]), "");
            headline(cv, self.current, next, self.goal as usize, 44, rx);
            legend(cv, 80, &[(ROUTE, rx.t(Msg::AssistantCurrent)), (DETOUR, rx.t(Msg::AssistantNew))]);
            for (i, (name, old, new)) in [
                (rx.t(Msg::AssistantRide), self.current.distance_m, next.distance_m),
                (rx.t(Msg::AssistantClimb), self.current.ascent_m, next.ascent_m),
                (rx.t(Msg::AssistantRough), self.current.rough_m, next.rough_m),
            ]
            .iter()
            .enumerate()
            {
                let top = 106 + i as i32 * 53;
                at_cap(cv, name, COLUMNS[0], top, Font::Caption, TextAlign::Left, SUBTEXT);
                let known = i != 1 || self.current.elevation_complete;
                let surface = i != 2 || (self.current.surface_attributed && self.current.unknown_m == 0);
                let a = table_distance(*old, i == 1, units);
                let b = table_distance(*new, i == 1, units);
                let a = if known && surface { a.as_str() } else { "--" };
                let b = if i != 2 || next.unknown_m == 0 { b.as_str() } else { "--" };
                at_cap(cv, a, COLUMNS[0], top + 18, Font::Body, TextAlign::Left, INK);
                at_cap(cv, b, rx.w - COLUMNS[0], top + 18, Font::Body, TextAlign::Right, INK);
                if i < 2 {
                    cv.hline(COLUMNS[0], top + 43, rx.w - 2 * COLUMNS[0], RULE);
                }
            }
            if self.ready || self.saving {
                button(cv, rx.w, if self.saving { rx.t(Msg::AssistantSaving) } else { rx.t(Msg::AssistantUseRoute) });
            } else {
                cv.text(
                    if self.unresolved { rx.t(Msg::AssistantSaveUnknown) } else { rx.t(Msg::AssistantUnavailable) },
                    Point::new(rx.w / 2, 282),
                    Font::Label,
                    TextAlign::Center,
                    INK,
                );
            }
            return;
        }
        let vp = if self.bounds.min_lon == self.bounds.max_lon && self.bounds.min_lat == self.bounds.max_lat {
            rx.state.viewport(rx.w as f32, rx.h as f32)
        } else {
            fit(self.bounds, rx.w, rx.h)
        };
        let active = rx.route.take();
        let chrome = [super::landmarks::header_box(rx.w), super::find_place::panel(rx.w, rx.h, PANEL_TOP)];
        super::map::draw_map_scene(cv, rx, &vp, None, &chrome);
        rx.route = active;
        let progress = self.progress_m;
        let proposed = rx.nav_preview;
        if let Some(scratch) = rx.scratch.as_deref_mut() {
            let (target, color) = cv.split();
            if let Some(route) = active {
                route.visit_points_between(progress, route.total_distance_m, |points| {
                    scratch.stroke_path(target, &vp, points.iter().copied(), color(ROUTE), 4);
                });
            }
            if self.ready {
                scratch.stroke_path(target, &vp, proposed.iter().copied(), color(DETOUR), 4);
            }
        }
        if self.ready {
            for (p, finish) in [(rx.nav_preview.first(), false), (rx.nav_preview.last(), true)] {
                if let Some(&(lon, lat)) = p {
                    let (x, y) = vp.to_screen(lon, lat);
                    if finish {
                        cv.round(rect(x - 5, y - 5, 11, 11), 2, INK);
                        cv.fill(rect(x - 2, y - 2, 5, 5), PARCHMENT);
                    } else {
                        cv.disc(Point::new(x, y), 6, INK);
                        cv.disc(Point::new(x, y), 3, PARCHMENT);
                    }
                }
            }
        }
        let mut count = heapless::String::<8>::new();
        if self.ready {
            let _ = write!(count, "{}/{}", self.ordinal, self.count);
        }
        super::landmarks::map_title(cv, rx.w, rx.t(Msg::AssistantEasier), &count);
        cv.fill(super::find_place::panel(rx.w, rx.h, PANEL_TOP), PARCHMENT);
        if let Some(next) = self.next.filter(|_| self.ready) {
            let goal = self.goal as usize;
            headline(cv, self.current, next, goal, 193, rx);
            legend(cv, 220, &[(ROUTE, rx.t(Msg::AssistantCurrent)), (DETOUR, rx.t(Msg::AssistantNew))]);
            let (old, new) = goal_costs(self.current, next, goal);
            for (x, value) in COLUMNS.into_iter().zip([old, new]) {
                at_cap(cv, &distance(value, goal == 0, units), x, 240, Font::Body, TextAlign::Left, INK);
            }
            button(cv, rx.w, rx.t(Msg::AssistantCompareRoutes));
        } else if self.phase == Phase::NoBetter && Goal::LessClimb.evaluable(self.current) {
            // Name what was compared, so "nothing" reads as a result and not as an error.
            let goals = if Goal::Smoother.evaluable(self.current) {
                Msg::AssistantComparedAll
            } else {
                Msg::AssistantComparedSome
            };
            super::find_place::panel_status(cv, COLUMNS[0], STATUS_CAP, rx.t(Msg::AssistantNoEasier), None);
            cv.hline(COLUMNS[0], 239, rx.w - 2 * COLUMNS[0], RULE);
            at_cap(cv, rx.t(Msg::AssistantCompared), COLUMNS[0], 253, Font::Caption, TextAlign::Left, SUBTEXT);
            let top = 278 - Font::Label.cap_top() as i32;
            wrapped_aligned(cv, rx.t(goals), COLUMNS[0], top, rx.w - 2 * COLUMNS[0], Font::Label, TextAlign::Left, INK);
        } else if self.phase == Phase::Stale {
            super::find_place::panel_status(
                cv,
                COLUMNS[0],
                STATUS_CAP,
                rx.t(Msg::AssistantPositionChanged),
                Some(rx.t(Msg::AssistantComparisonExpired)),
            );
            button(cv, rx.w, rx.t(Msg::AssistantCompareAgain));
        } else if let Some(title) = match (self.phase, self.failure) {
            (Phase::Failed, Some(obc_route::NavError::Exhausted)) => Some(Msg::AssistantSearchLimit),
            (Phase::Failed, Some(obc_route::NavError::NoPath)) => Some(Msg::AssistantNoConnection),
            (Phase::Failed, _) => Some(Msg::AssistantSearchFailed),
            (Phase::NoBetter, _) => Some(Msg::AssistantNoComparison),
            _ => None,
        } {
            super::find_place::panel_status(cv, COLUMNS[0], STATUS_CAP, rx.t(title), None);
        } else {
            // The comparison runs: nothing here takes Select, and Back cancels it.
            super::find_place::panel_status(cv, COLUMNS[0], STATUS_CAP, rx.t(Msg::AssistantComparing), None);
            legend(cv, 240, &[(ROUTE, rx.t(Msg::AssistantCurrentRoute))]);
            foot(cv, rx.w, rx.h, rx.settings.language, &[Part::Text(rx.t(Msg::ExitCancel)), Part::Back]);
        }
    }
}

/// The left edges of the Current and the New columns.
const COLUMNS: [i32; 2] = [20, 136];
/// The cap top of a status in the panel.
const STATUS_CAP: i32 = 205;

/// The key of the route lines: a short stroke in each line's colour and its name.
fn legend(cv: &mut impl Surface, cap: i32, keys: &[(u16, &str)]) {
    for ((color, name), x) in keys.iter().zip(COLUMNS) {
        cv.fill(rect(x, cap + 4, 16, 4), *color);
        at_cap(cv, name, x + 22, cap, Font::Caption, TextAlign::Left, SUBTEXT);
    }
}

/// The current and the new totals of the metric that `goal` improves.
fn goal_costs(current: Costs, next: Costs, goal: usize) -> (u32, u32) {
    match goal {
        0 => (current.ascent_m, next.ascent_m),
        1 => (current.rough_m, next.rough_m),
        _ => (current.distance_m, next.distance_m),
    }
}

/// The saving of the selected goal in one centred line: "2 km shorter".
fn headline(cv: &mut impl Surface, current: Costs, next: Costs, goal: usize, cap: i32, rx: &super::Render) {
    let (old, new) = goal_costs(current, next, goal);
    let word = if new > old {
        Msg::AssistantMoreThanNow
    } else {
        [Msg::AssistantLessClimbBy, Msg::AssistantLessRoughBy, Msg::AssistantShorterBy][goal]
    };
    let mut line = heapless::String::<48>::new();
    let saving = distance(Goal::ALL[goal].saving(current, next), goal == 0, rx.settings.units);
    let _ = write!(line, "{saving} {}", rx.t(word));
    let font = fit_font(&line, rx.w - 24, &[Font::Body, Font::Label, Font::Caption]);
    at_cap(cv, &line, rx.w / 2, cap, font, TextAlign::Center, INK);
}

/// The one control of the panel: Select acts on it.
fn button(cv: &mut impl Surface, w: i32, text: &str) {
    rows::action_row(cv, rows::row_rect(271, w, 39), text, None, true, true, rows::Guard::Press, 0.0);
}

fn fit(b: BBox, w: i32, h: i32) -> Viewport {
    let lat = b.min_lat + (b.max_lat - b.min_lat) / 2;
    let aspect = libm::cosf(lat as f32 * core::f32::consts::PI / 180_000_000.0);
    let zoom = ((w - 48) as f32 / ((b.max_lon - b.min_lon).max(1) as f32 * aspect))
        .min(104.0 / (b.max_lat - b.min_lat).max(1) as f32);
    Viewport::new(
        w as f32,
        h as f32,
        b.min_lon + (b.max_lon - b.min_lon) / 2,
        lat - ((h as f32 / 2.0 - 114.0) / zoom) as i32,
        zoom,
    )
}
fn distance(value: u32, ascent: bool, units: crate::settings::Units) -> heapless::String<16> {
    if ascent {
        super::vocab::fmt::spaced_unit(&super::vocab::fmt::elevation_short(Some(value), units))
    } else {
        super::vocab::fmt::distance_coarse_spaced("", value, units)
    }
}

// The comparison columns each have room for six Body characters. The saving above the
// table retains the ordinary precision when large totals need a coarser unit here.
fn table_distance(value: u32, ascent: bool, units: crate::settings::Units) -> heapless::String<16> {
    let mut text = distance(value, ascent, units);
    if text.len() > 6 {
        text.clear();
        let (quantity, unit) = if ascent && units.is_imperial() {
            (((u64::from(value) * 328_084 + 50_000_000) / 100_000_000), "kft")
        } else if ascent {
            ((u64::from(value) + 500) / 1000, "km")
        } else if units.is_imperial() {
            ((u64::from(value) + 804_672) / 1_609_344, "kmi")
        } else {
            ((u64::from(value) + 500_000) / 1_000_000, "Mm")
        };
        let _ = write!(text, "{quantity}{unit}");
        if text.len() > 6 {
            text.clear();
            let _ = text.push_str("--");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_values_fit_both_columns_with_normal_units() {
        use crate::settings::Units;
        for units in [Units::Metric, Units::Imperial] {
            for value in [0, 999, 1608, 3100, 3200, 10_000, 100_000, u32::MAX] {
                for ascent in [false, true] {
                    assert!(table_distance(value, ascent, units).len() <= 6);
                }
            }
        }
        assert_eq!(table_distance(3200, true, Units::Imperial).as_str(), "10kft");
        assert_eq!(distance(100, true, Units::Imperial).as_str(), "328 ft");
    }
    #[test]
    fn retained_review_costs_do_not_make_stale_or_unresolved_actions_available() {
        let mut state = State::new();
        state.review = true;
        state.phase = Phase::Ready;
        state.choices[0] = Some(crate::easier::Candidate {
            objective: obc_route::nav::Objective::Profile,
            costs: state.current,
            crc: 1,
        });
        let mut screen = EasierScreen::new();
        screen.update(&state, ReviewStatus::Preview);
        assert!(screen.ready && screen.review && screen.next.is_some());
        screen.update(&state, ReviewStatus::Saving);
        assert!(screen.saving && !screen.ready);
        screen.update(&state, ReviewStatus::Unresolved);
        assert!(screen.unresolved && !screen.ready && !screen.saving);
        state.phase = Phase::Failed;
        screen.update(&state, ReviewStatus::Idle);
        assert!(screen.review && screen.next.is_some());
        assert!(!screen.ready && !screen.saving && !screen.unresolved);
    }
}
