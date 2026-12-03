//! Source-derived nearby cards and pre-paginated reading, with shared Visit detail.
use super::{
    find_place,
    palette::*,
    vocab::{
        chrome::{at_cap, first_line_and_rest, title_bar},
        fmt::spaced_unit,
        list, rows,
    },
    Ctx, RenderFrame, Screen, Transition,
};
use crate::{landmarks::Status, Gesture, Msg};
use core::fmt::Write;
use embedded_graphics::{draw_target::DrawTarget, prelude::Point, primitives::Rectangle};
/// Top row of the opaque bottom panel, and the camera's bottom bound.
const PANEL_TOP: i32 = 208;

use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Canvas, Surface,
};
#[derive(Debug)]
pub struct LandmarksScreen;
#[derive(Debug)]
pub struct LandmarkSourcesScreen;
impl LandmarksScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let state = &mut cx.landmarks;
        match g {
            Gesture::Back if state.reading => {
                state.reading = false;
            }
            Gesture::Back => return Transition::Pop,
            Gesture::Step(n) if state.reading => {
                let Some(article) = state.article else {
                    return Transition::None;
                };
                let count = article.text_pages as usize + usize::from(state.photo_available);
                let next = list::step_selection(state.page as usize, n, count);
                if next == article.text_pages as usize {
                    if let Some(selection) = state.selection() {
                        return Transition::Push(Screen::LandmarkPhoto(
                            super::LandmarkPhotoScreen::content(selection, &state.name).linked(),
                        ));
                    }
                } else {
                    state.page = next as u16;
                }
            }
            Gesture::Step(n) => {
                state.selected =
                    list::step_selection(state.selected, n, state.rows.len() + usize::from(state.more) + 1);
                state.invalidate_selection();
            }
            Gesture::Press
                if (!state.ready() && state.status != Status::Loading)
                    || (!state.reading && state.selected >= state.rows.len()) =>
            {
                let next = state.ready() && state.more && state.selected == state.rows.len();
                if !next {
                    if let Some(fix) = cx.state.user_fix {
                        state.origin = (fix.lon, fix.lat);
                        state.generation = None;
                    } else {
                        state.status = Status::NoFix;
                        return Transition::None;
                    }
                }
                state.restart(next);
            }
            Gesture::Press if state.ready() && state.record.is_some() => {
                if !state.reading {
                    state.reading = true;
                    state.page = 0;
                } else if let Some(poi) = detail(state) {
                    return Transition::Push(Screen::PoiDetail(
                        super::PoiDetailScreen::new(poi).landmark(state.record.unwrap().category),
                    ));
                }
            }
            _ => {}
        }
        Transition::None
    }
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        if rx.landmarks.reading {
            reading(cv, rx, false);
            return;
        }
        let state = rx.landmarks;
        let (mut min, mut max) = (state.origin, state.origin);
        for row in &state.rows {
            min = (min.0.min(row.position.0), min.1.min(row.position.1));
            max = (max.0.max(row.position.0), max.1.max(row.position.1));
        }
        let vp = super::find_place::fit(min, max, rx.w, rx.h, PANEL_TOP);
        let chrome = [header_box(rx.w), super::find_place::panel(rx.w, rx.h, PANEL_TOP)];
        let _ = super::map::draw_map_scene(cv, rx, &vp, None, &chrome);
        for (i, row) in rx.landmarks.rows.iter().enumerate() {
            let (x, y) = vp.to_screen(row.position.0, row.position.1);
            cv.round(rect(x - 11, y - 12, 23, 24), 4, if i == rx.landmarks.selected { AMBER } else { PARCHMENT });
            cv.text(
                letter(i),
                Point::new(x, y - 12),
                Font::Label,
                TextAlign::Center,
                if i == rx.landmarks.selected { ON_ACCENT } else { INK },
            );
        }
        let (x, y) = vp.to_screen(rx.landmarks.origin.0, rx.landmarks.origin.1);
        cv.disc(Point::new(x, y), 5, INK);
        map_title(cv, rx.w, rx.t(Msg::AssistantLandmarks), "");
        cv.fill(super::find_place::panel(rx.w, rx.h, PANEL_TOP), PARCHMENT);
        let state = rx.landmarks;
        let mut radius = heapless::String::<16>::new();
        super::vocab::fmt::write_distance_coarse(&mut radius, "", 10_000, rx.settings.units);
        let mut range = heapless::String::<32>::new();
        let _ = write!(range, "{} {}", rx.t(Msg::AssistantWithin), spaced_unit::<16>(&radius));
        if state.selected >= state.rows.len() && state.status == Status::Ready {
            let more = state.more && state.selected == state.rows.len();
            let title = rx.t(if more { Msg::AssistantMoreLandmarks } else { Msg::AssistantRefresh });
            find_place::door_card(cv, rx.w, title, &range);
            return;
        }
        let Some(record) = state.record.filter(|_| state.ready()) else {
            find_place::panel_status(
                cv,
                find_place::CARD_X,
                find_place::STATUS_CAP,
                rx.t(status(state.status)),
                (state.status == Status::Empty).then_some(&*range),
            );
            if state.status != Status::Loading {
                let area = rows::row_rect(find_place::PANEL_ROW_TOP, rx.w, rows::ROW_ONE);
                rows::action_row(cv, area, rx.t(Msg::AssistantRefresh), None, true, true, rows::Guard::Press, 0.0);
            }
            return;
        };
        let area = find_place::card(cv, rx.w);
        let caption = if state.status == Status::Partial { Msg::AssistantPartialData } else { kind(record.category) };
        find_place::card_badge(cv, area, letter(state.selected), rx.t(caption));
        let room = area.size.width as i32 - 2 * (find_place::CARD_X - area.top_left.x);
        card_name(cv, &state.name, room, rx);
        let mut away = heapless::String::<16>::new();
        super::vocab::fmt::write_distance_coarse(
            &mut away,
            "",
            state.selected().unwrap().key.distance_m,
            rx.settings.units,
        );
        let line = rect(area.top_left.x, LINE_CAP - 8, area.size.width as i32, 30);
        let read_right = area.top_left.x + area.size.width as i32 - 26;
        let read = rx.t(Msg::AssistantRead);
        at_cap(cv, read, read_right, LINE_CAP, Font::Label, TextAlign::Right, ON_ACCENT);
        // The way there drops its word before it runs into Read, then steps down in font.
        let room = read_right - text_width(read, Font::Label) as i32 - 8 - find_place::CARD_X;
        let away: heapless::String<16> = spaced_unit(&away);
        let mut label = heapless::String::<40>::new();
        let _ = write!(label, "{away} {}", rx.t(Msg::AssistantStraight));
        if text_width(&label, Font::Label) as i32 > room {
            label.clear();
            let _ = label.push_str(&away);
        }
        let font = if text_width(&label, Font::Label) as i32 <= room { Font::Label } else { Font::Caption };
        at_cap(cv, &label, find_place::CARD_X, LINE_CAP, font, TextAlign::Left, ON_ACCENT);
        rows::chevron(cv, line, ON_ACCENT);
    }
}

/// The cap top of the card's last line.
const LINE_CAP: i32 = 289;

/// The landmark's name on its card: one Body line, else one Label line, else two Label lines.
fn card_name(cv: &mut impl Surface, name: &str, room: i32, rx: &RenderFrame<'_, '_>) {
    let x = find_place::CARD_X;
    for font in [Font::Body, Font::Label] {
        if text_width(name, font) as i32 <= room {
            at_cap(cv, name, x, find_place::NAME_CAP, font, TextAlign::Left, ON_ACCENT);
            return;
        }
    }
    let (first, rest) = first_line_and_rest(name, room, Font::Label);
    at_cap(cv, &first, x, 245, Font::Label, TextAlign::Left, ON_ACCENT);
    let row = rect(x, 266 - Font::Label.cap_top() as i32, room, Font::Label.line_height() as i32);
    let rest = rx.marquee.fit(rest, room, Font::Label, Some(row));
    at_cap(cv, &rest, x, 266, Font::Label, TextAlign::Left, ON_ACCENT);
}
impl LandmarkSourcesScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Back | Gesture::Press => return Transition::Pop,
            Gesture::Step(n) => {
                cx.landmarks.source_page = list::step_selection(
                    cx.landmarks.source_page as usize,
                    n,
                    cx.landmarks.source_pages.max(1) as usize,
                ) as u16
            }
            _ => {}
        }
        Transition::None
    }
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        reading(cv, rx, true);
    }
}
pub(crate) fn detail(state: &crate::landmarks::Landmarks) -> Option<obc_reader::Poi> {
    let record = state.record?;
    let metadata = record.osm?;
    let mut name = heapless::String::new();
    for c in state.name.chars() {
        if name.push(c).is_err() {
            break;
        }
    }
    Some(obc_reader::Poi {
        opening: obc_reader::hours::OpeningStatus::Unknown,
        metadata,
        lon: record.lon,
        lat: record.lat,
        subtype: 0,
        name,
        hours_ref: record.hours_ref,
        distance_m: state.selected()?.key.distance_m,
    })
}
pub(super) fn reading<D, F>(cv: &mut Canvas<D, F>, rx: &RenderFrame<'_, '_>, sources: bool)
where
    D: DrawTarget,
    F: Fn(u16) -> D::Color,
{
    cv.clear(PARCHMENT);
    super::vocab::chrome::frame_outline(cv, rx.w, rx.h);
    let state = rx.landmarks;
    // Sources stand on their own: a record with a photo and no text still credits that photo.
    let content = state.ready() && (sources || state.article.is_some());
    let page = content.then(|| {
        if sources {
            (state.source_page + 1, state.source_pages)
        } else {
            (state.page + 1, state.article.map_or(0, |a| a.text_pages as u16) + u16::from(state.photo_available))
        }
    });
    if sources {
        let mut count = heapless::String::<12>::new();
        if let Some((current, total)) = page {
            let _ = write!(count, "{current}/{total}");
        }
        title_bar(cv, rx.w, rx.t(Msg::RideContextSources), &count);
    } else {
        name_header(cv, &state.name, page, Some(&rx.marquee));
    }
    if !content {
        cv.text(rx.t(status(state.status)), Point::new(12, 100), Font::Label, TextAlign::Left, INK);
        return;
    }
    if sources {
        // A failed read keeps the last work's first screen, so this can briefly exceed the page.
        let screen = state.source_page.saturating_sub(state.source_first);
        source_layout(state.source_photo, &state.text, |at, y, line| {
            let (text, color) = match line {
                SourceLine::Caption(msg) => (rx.t(msg), SUBTEXT),
                SourceLine::Note(msg) => (rx.t(msg), INK),
                SourceLine::Value(value) => (value, INK),
            };
            if at == screen {
                cv.text(text, Point::new(12, y), Font::Label, TextAlign::Left, color);
            }
        });
    } else {
        for (i, line) in state.text.lines().enumerate() {
            cv.text(line, Point::new(12, 40 + i as i32 * TEXT_PITCH), Font::Label, TextAlign::Left, INK);
        }
    }
    if sources || state.peak.is_some() {
        page_foot(cv, rx, page.map_or(0, |(_, total)| total));
    } else {
        visit_button(cv, rx);
    }
}

/// The pitch of an article's lines. A full page's last line clears the foot's rule.
const TEXT_PITCH: i32 = 23;

/// The foot of a page that only pages: Up and Down turn it, when there is another page.
pub(super) fn page_foot(cv: &mut impl Surface, rx: &RenderFrame<'_, '_>, pages: u16) {
    use super::vocab::foot::{foot, Part};
    if pages > 1 {
        foot(cv, rx.w, rx.h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::AssistantPage))]);
    }
}

/// The landmark's Visit button: Select opens the place's details, which say whether a route
/// can reach it.
pub(super) fn visit_button(cv: &mut impl Surface, rx: &RenderFrame<'_, '_>) {
    let label = rx.t(visit_action(rx.landmarks, rx.poi_scratch, rx.settings.bike_type));
    let area = rows::row_rect(VISIT_TOP, rx.w, rx.h - 10 - VISIT_TOP);
    rows::action_row(cv, area, label, None, true, true, rows::Guard::Press, 0.0);
}
/// The top of the Visit button, under a full page of text and under the photo.
const VISIT_TOP: i32 = 280;

/// One drawn line of a Sources screen.
pub(crate) enum SourceLine<'a> {
    Caption(Msg),
    Value(&'a str),
    Note(Msg),
}

/// Lay out one credited work as caption and value rows, from its four credit fields one per line.
/// An article leads with its title and authors, then names its text revision. A row that does not
/// fit below the last one starts the work's next screen; only a row taller than a whole screen
/// splits. Returns the work's screen count.
pub(crate) fn source_layout(photo: bool, fields: &str, mut emit: impl FnMut(u16, i32, SourceLine<'_>)) -> u16 {
    const TOP: i32 = 42;
    /// The lowest line top whose glyphs clear the foot's rule.
    const LAST: i32 = 250;
    const GAP: i32 = 4;
    let pitch = super::vocab::chrome::wrapped_line_pitch(Font::Label);
    let mut values = ["", "", "", ""];
    for (slot, value) in values.iter_mut().zip(fields.split('\n')) {
        *slot = value;
    }
    let order = if photo {
        [
            (Msg::AssistantSourcePhoto, values[0]),
            (Msg::AssistantSourceFile, values[1]),
            (Msg::AssistantSourceAuthor, values[2]),
            (Msg::AssistantSourceLicense, values[3]),
        ]
    } else {
        [
            (Msg::AssistantSourceArticle, values[1]),
            (Msg::AssistantSourceAuthors, values[2]),
            (Msg::AssistantSourceText, values[0]),
            (Msg::AssistantSourceLicense, values[3]),
        ]
    };
    // The article is an excerpt; the photo is resized and dithered to the panel palette.
    let changes = if photo { Msg::AssistantSourceResized } else { Msg::AssistantSourceExcerpt };
    let rows =
        order.into_iter().map(|(caption, value)| (caption, Some(value))).chain([(Msg::AssistantSourceChanges, None)]);
    let (mut screen, mut y) = (0, TOP);
    for (caption, value) in rows.filter(|(_, value)| *value != Some("")) {
        let mut lines = 1;
        if let Some(value) = value {
            lines = 0;
            let mut wrapped = super::vocab::chrome::WrappedLines::new(value, 216, Font::Label);
            while wrapped.next().is_some() {
                lines += 1;
            }
        }
        if y != TOP {
            y += GAP;
            if y + lines * pitch > LAST {
                (screen, y) = (screen + 1, TOP);
            }
        }
        emit(screen, y, SourceLine::Caption(caption));
        y += pitch;
        let Some(value) = value else {
            emit(screen, y, SourceLine::Note(changes));
            y += pitch;
            continue;
        };
        let mut wrapped = super::vocab::chrome::WrappedLines::new(value, 216, Font::Label);
        while let Some(line) = wrapped.next() {
            if y > LAST {
                (screen, y) = (screen + 1, TOP);
            }
            emit(screen, y, SourceLine::Value(line));
            y += pitch;
        }
    }
    screen + 1
}

pub(super) fn visit_action(
    state: &crate::landmarks::Landmarks,
    scratch: &super::poi_list::PoiScratch,
    profile: crate::settings::BikeType,
) -> Msg {
    if !state.ready()
        || state.record.is_none()
        || !scratch.detail_valid
        || scratch.detail_source != state.record.and_then(|r| r.osm).map_or(0, |m| m.source.0)
    {
        Msg::AssistantAccessUnavailable
    } else if state
        .record
        .and_then(|r| r.osm)
        .and_then(|m| m.approach)
        .is_some_and(|a| a.profile_mask & (1 << profile as u8) != 0)
    {
        Msg::AssistantVisit
    } else {
        Msg::AssistantNoAccess
    }
}
/// The band a map screen's top title bar inks: the rounded bar and the four-pixel margin round it,
/// which the results and review screens also fill with parchment. Passed as chrome, so a settlement
/// name keeps off it.
pub(super) fn header_box(w: i32) -> Rectangle {
    rect(0, 0, w, 40)
}

/// The title bar of a map screen, on the parchment band of [`header_box`].
pub(super) fn map_title(cv: &mut impl Surface, w: i32, title: &str, right: &str) {
    cv.fill(header_box(w), PARCHMENT);
    title_bar(cv, w, title, right);
}

/// The bar of a page that a place names: the name as it is written, in the Label font, or the
/// Caption font when the Label font cannot show it whole beside the page count.
pub(super) fn name_header(
    cv: &mut impl Surface,
    name: &str,
    page: Option<(u16, u16)>,
    marquee: Option<&super::vocab::marquee::MarqueeFrame>,
) {
    cv.round(rect(4, 4, 232, 34), 6, WOOD);
    let mut count = heapless::String::<12>::new();
    if let Some((current, total)) = page {
        let _ = write!(count, "{current}/{total}");
    }
    let reserved = if count.is_empty() { 0 } else { text_width(&count, Font::Label) as i32 + 12 };
    let budget = 216 - reserved;
    let font = if text_width(name, Font::Label) as i32 <= budget { Font::Label } else { Font::Caption };
    let name = match marquee {
        Some(marquee) => marquee.fit(name, budget, font, Some(rect(4, 4, 232, 34))),
        None => super::vocab::marquee::fit(name, budget, font),
    };
    cv.text_vcentered(&name, 12, (4, 34), font, TextAlign::Left, BAR_TEXT);
    cv.text(&count, Point::new(228, 9), Font::Label, TextAlign::Right, BAR_TEXT);
}
fn letter(i: usize) -> &'static str {
    ["A", "B", "C", "D"][i.min(3)]
}
pub(super) fn kind(category: u8) -> Msg {
    match category {
        1 => Msg::AssistantNatural,
        2 => Msg::AssistantCastle,
        3 => Msg::AssistantArchaeology,
        4 => Msg::AssistantAbbey,
        5 => Msg::AssistantCathedral,
        6 => Msg::AssistantPass,
        7 => Msg::AssistantMountainHut,
        8 => Msg::AssistantObservationTower,
        9 => Msg::AssistantBridgeAqueduct,
        10 => Msg::AssistantDam,
        11 => Msg::AssistantIndustrialHeritage,
        12 => Msg::AssistantPilgrimageChurch,
        13 => Msg::AssistantLighthouse,
        14 => Msg::AssistantBoundaryOddity,
        15 => Msg::AssistantGhostTown,
        16 => Msg::AssistantMineralSpring,
        _ => Msg::AssistantLandmark,
    }
}
fn status(status: Status) -> Msg {
    match status {
        Status::Loading => Msg::AssistantLandmarksLoading,
        Status::Missing => Msg::AssistantLandmarksMissing,
        Status::Unsupported => Msg::AssistantUnsupported,
        Status::Failed => Msg::AssistantContentUnavailable,
        Status::Partial => Msg::AssistantPartialData,
        Status::NoFix => Msg::AssistantNoFix,
        Status::NoMap => Msg::AssistantNoMap,
        Status::Stale => Msg::AssistantRefreshNeeded,
        Status::Empty => Msg::AssistantNoneFound,
        _ => Msg::AssistantSelectLandmark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::t, settings::Language};
    use obc_formats::obcm::{landmarks::*, PoiApproach, PoiMetadata, SourceId};

    /// The layout counts every caption and the Changes note as one line, in every language.
    #[test]
    fn source_captions_fit_one_line_in_every_language() {
        let messages = [
            Msg::AssistantSourceText,
            Msg::AssistantSourceArticle,
            Msg::AssistantSourceAuthors,
            Msg::AssistantSourceLicense,
            Msg::AssistantSourcePhoto,
            Msg::AssistantSourceFile,
            Msg::AssistantSourceAuthor,
            Msg::AssistantSourceChanges,
            Msg::AssistantSourceResized,
            Msg::AssistantSourceExcerpt,
        ];
        for language in Language::ALL {
            for msg in messages {
                let label = t(msg, language);
                assert!(text_width(label, Font::Label) <= 216, "{label:?} does not fit one line in {language:?}");
            }
        }
    }

    #[test]
    fn sources_wrap_by_word_and_start_a_screen_only_for_a_whole_row() {
        let lines = |photo: bool, fields: &str| {
            let mut lines = std::vec::Vec::new();
            let screens = source_layout(photo, fields, |screen, y, line| {
                let text = match line {
                    SourceLine::Caption(msg) | SourceLine::Note(msg) => t(msg, Language::En).into(),
                    SourceLine::Value(value) => std::string::String::from(value),
                };
                lines.push((screen, y, text));
            });
            (screens, lines)
        };
        let licence = "CC BY-SA 4.0 creativecommons.org/licenses/by-sa/4.0/";
        let article =
            std::format!("en.wikipedia.org/?oldid=1322295338\nDunlough Castle\nWikipedia contributors\n{licence}");
        let (screens, text) = lines(false, &article);
        assert_eq!(screens, 2);
        let drawn: std::vec::Vec<_> = text.iter().map(|(screen, _, line)| (*screen, line.as_str())).collect();
        assert_eq!(
            drawn,
            [
                (0, "Article"),
                (0, "Dunlough Castle"),
                (0, "Authors"),
                (0, "Wikipedia"),
                (0, "contributors"),
                (0, "Text"),
                (0, "en.wikipedia.org/"),
                (0, "?oldid=1322295338"),
                (1, "License"),
                (1, "CC BY-SA 4.0"),
                (1, "creativecommons."),
                (1, "org/licenses/"),
                (1, "by-sa/4.0/"),
                (1, "Changes"),
                (1, "Excerpt"),
            ]
        );
        // No creator: its row is left out, and the photo states its changes.
        let (screens, text) = lines(true, "Wikimedia Commons\nRuin.jpg\n\nCC0 1.0");
        assert_eq!(screens, 1);
        let drawn: std::vec::Vec<_> = text.iter().map(|(_, _, line)| line.as_str()).collect();
        assert_eq!(
            drawn,
            ["Photo", "Wikimedia Commons", "File", "Ruin.jpg", "License", "CC0 1.0", "Changes", "Resized, dithered"]
        );
        let long = std::format!("Wikimedia Commons\n{}\nAn author\nCC BY 4.0", "Word ".repeat(40).trim_end());
        let (screens, text) = lines(true, &long);
        // The File row does not fit below Photo, starts the next screen, and is taller than it.
        assert_eq!(screens, 3);
        assert!(text.iter().all(|(_, y, _)| (42..=258).contains(y)));
        let author = text.iter().position(|(_, _, line)| line == "Author").unwrap();
        assert_eq!(text[author + 1].0, text[author].0, "a caption never ends a screen without its value");
    }

    #[test]
    fn every_landmark_category_has_a_label_that_fits_both_cards() {
        let expected = [
            "Natural site",
            "Castle / ruin",
            "Archaeology",
            "Abbey",
            "Cathedral",
            "Pass",
            "Mountain hut",
            "Lookout tower",
            "Bridge/aqueduct",
            "Dam",
            "Industrial site",
            "Pilgrim church",
            "Lighthouse",
            "Boundary oddity",
            "Ghost town",
            "Spring",
        ];

        for (index, expected) in expected.into_iter().enumerate() {
            let category = index as u8 + 1;
            assert_eq!(t(kind(category), Language::En), expected);
            for language in Language::ALL {
                let label = t(kind(category), language);
                assert!(
                    text_width(label, Font::Label) <= 16 * Font::Label.char_width(),
                    "category {category} does not fit the landmark card in {language:?}: {label:?}"
                );
                assert!(label.len() <= 37, "category {category} overflows the card label buffer in {language:?}");
            }
        }
        assert_eq!(t(kind(0), Language::En), "Landmark");
        assert_eq!(t(kind(17), Language::En), "Landmark");
    }

    #[test]
    fn article_and_photo_visit_availability_require_the_selected_sources_access() {
        let mut state = crate::landmarks::Landmarks::new();
        state.status = Status::Ready;
        state.record = Some(LandmarkRecord {
            qid: 1,
            lon: 0,
            lat: 0,
            category: 2,
            hours_ref: 0,
            osm: None,
            name: ContentRef::default(),
            articles: ContentRef::default(),
            photo: ContentRef::default(),
            photo_attribution: ContentRef::default(),
        });
        let mut scratch = super::super::PoiScratch::new();
        scratch.detail_valid = true;
        assert!(matches!(visit_action(&state, &scratch, crate::settings::BikeType::Road), Msg::AssistantNoAccess));
        state.record.as_mut().unwrap().osm = Some(PoiMetadata {
            source: SourceId(42),
            approach: Some(PoiApproach { source: SourceId(43), lat: 0, lon: 0, profile_mask: 1 }),
        });
        assert!(matches!(
            visit_action(&state, &scratch, crate::settings::BikeType::Road),
            Msg::AssistantAccessUnavailable
        ));
        scratch.detail_source = 42;
        assert!(matches!(visit_action(&state, &scratch, crate::settings::BikeType::Road), Msg::AssistantVisit));
        assert!(matches!(visit_action(&state, &scratch, crate::settings::BikeType::Gravel), Msg::AssistantNoAccess));
        scratch.detail_schedule = obc_reader::WeeklySchedule::decode(&[0; 29]);
        assert!(matches!(visit_action(&state, &scratch, crate::settings::BikeType::Road), Msg::AssistantVisit));
        assert!(matches!(visit_action(&state, &scratch, crate::settings::BikeType::Road), Msg::AssistantVisit));
        state.invalidate();
        assert!(matches!(
            visit_action(&state, &scratch, crate::settings::BikeType::Road),
            Msg::AssistantAccessUnavailable
        ));
    }
}
