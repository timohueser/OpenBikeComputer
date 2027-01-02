//! The chance that a rider or a walker finds a way shut. A route pays for that chance what a shut
//! way costs on arrival: the way back to the last junction and the way round. So it takes a doubtful
//! way only where the way saves more than it risks.
use crate::source::Tags;
use planner_router::{
    closures::{Closure, Kind},
    model::{BIKE, FOOT, PUSH},
};

/// The metres that a shut way costs on arrival. From 2 to 5 km the expected length of a trip across a
/// doubtful way hardly changes, and 5 km meets the fewest shut ways.
const SHUT_M: f64 = 5000.0;
/// A chance is stored in steps of 5 %.
const STEP: f64 = 0.05;
/// The chance of a private way on a signed route: the route has its right of way.
const SIGNED: u8 = 1;

/// The chance of `kind` in steps. A farm or forest road is open to a rider and a walker, and
/// `use_sidepath`, `discouraged` and a main road shut nothing. A condition depends on the date of the ride.
fn steps(kind: Kind) -> u8 {
    match kind {
        Kind::Reported => 15,
        Kind::Locked => 12,
        Kind::Private => 7,
        Kind::Permit | Kind::Limited | Kind::Unclear => 2,
        Kind::Farm | Kind::Sidepath | Kind::Discouraged | Kind::Seasonal | Kind::Conditional | Kind::MainRoad => 0,
    }
}

/// The chances of a way or a node that is shut on arrival: by bike in the low four bits, on foot
/// and pushing in the high four.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Risk(pub u8);

impl Risk {
    pub fn of(closures: &[(u8, Closure)]) -> Self {
        let most = |mode| closures.iter().filter(|(m, _)| m & mode != 0).map(|(_, c)| steps(c.kind)).max().unwrap_or(0);
        Risk(most(BIKE) | most(FOOT | PUSH) << 4)
    }

    /// The steps of `mode`, where `signed` is whether a route for the mode follows the way.
    pub fn steps(self, mode: u8, signed: bool) -> u8 {
        let steps = if mode == BIKE { self.0 & 15 } else { self.0 >> 4 };
        if signed && steps <= 7 {
            steps.min(SIGNED)
        } else {
            steps
        }
    }

    pub fn none(self, mode: u8) -> bool {
        self.steps(mode, false) == 0
    }
}

/// The factor of a way: the walk in and back again.
pub fn length_factor(steps: u8) -> f64 {
    1.0 + 2.0 * STEP * f64::from(steps)
}

/// The metres that the turn from a way onto the next costs, once for each doubtful stretch however
/// many ways it has. A gate on a doubtful way adds only what it has above the way.
pub fn entry(before: u8, after: u8, node: u8) -> f64 {
    SHUT_M * STEP * f64::from(after.saturating_sub(before) + node.saturating_sub(before.max(after)))
}

const NOTES: [&str; 6] = ["note", "description", "fixme", "access:note", "note:access", "access:description"];
const SHUT: [&str; 21] = [
    "gesperrt",
    "sperrung",
    "unpassierbar",
    "nicht passierbar",
    "nicht mehr passierbar",
    "nicht mehr begehbar",
    "betreten verboten",
    "betretungsverbot",
    "abgerutscht",
    "eingestürzt",
    "trail closed",
    "path closed",
    "road closed",
    "bridge closed",
    "closed due",
    "closed because",
    "closed until",
    "washed away",
    "impassable",
    "fermé",
    "chiuso",
];
/// Words that say the closure is for others, for a part of the time, over, or somewhere else.
const OTHERS: [&str; 26] = [
    "kfz",
    "kraftfahr",
    "motor",
    "lkw",
    "pkw",
    "auto",
    "reiter",
    "reiten",
    "fahrzeug",
    "vehicle",
    "loipe",
    "winden",
    "umleitung",
    "aufstufung",
    "abstufung",
    "nicht gesperrt",
    "nicht mehr gesperrt",
    "pferd",
    "gespann",
    "busse",
    "langläufer",
    "während",
    "nässe",
    "winter",
    "abgeschlossen",
    "?",
];
const RIDERS: [&str; 7] = ["radfahr", "fahrrad", "fahrräder", "bicycle", "cyclist", "mtb", "velo"];
/// Words that name walkers beside riders.
const WALKERS_TOO: [&str; 8] = [
    "und fußgänger",
    "fußgänger und",
    "und wanderer",
    "wanderer und",
    "and pedestrians",
    "pedestrians and",
    "and walkers",
    "walkers and",
];
const GROWN: [&str; 4] = ["zugewachsen", "überwuchert", "verwachsen", "overgrown"];

fn notes<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> impl Iterator<Item = (&'a str, String)> {
    tags.filter(|(key, _)| NOTES.contains(key)).map(|(_, text)| (text, text.to_lowercase()))
}

/// The modes that a mapper wrote are shut out, and the words. Many ways that are shut for years
/// keep their open tags and have only such a note.
pub fn reported<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<(u8, &'a str)> {
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    notes(tags).find(|(_, text)| has(text, &SHUT) && !has(text, &OTHERS)).map(|(text, lower)| {
        let modes = if has(&lower, &RIDERS) && !has(&lower, &WALKERS_TOO) { BIKE } else { BIKE | FOOT | PUSH };
        (modes, text)
    })
}

/// Whether plants or fallen trees are in the way.
pub fn overgrown(tags: &Tags) -> bool {
    tags.get("obstacle").is_some_and(|value| value != "no")
        || notes(tags.iter()).any(|(_, text)| GROWN.iter().any(|word| text.contains(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_pays_its_chance_once_and_a_gate_only_what_it_adds() {
        let private = steps(Kind::Private);
        assert_eq!(entry(0, private, 0).round(), 1750.0);
        assert_eq!(entry(private, private, 0), 0.0);
        assert_eq!(entry(private, 0, 0), 0.0);
        assert_eq!(entry(0, private, private), entry(0, private, 0));
        assert_eq!(entry(0, private, steps(Kind::Locked)).round(), 3000.0);
        assert_eq!(entry(private, private, steps(Kind::Locked)).round(), 1250.0);
        assert_eq!(entry(0, 0, steps(Kind::Unclear)).round(), 500.0);
    }

    #[test]
    fn a_signed_route_vouches_for_a_private_way_and_not_for_a_reported_closure() {
        let risk = |kind| Risk::of(&[(FOOT | PUSH, Closure { kind, condition: String::new() })]);
        assert!(risk(Kind::Private).none(BIKE) && !risk(Kind::Private).none(FOOT));
        assert_eq!(risk(Kind::Private).steps(FOOT, true), 1);
        assert_eq!(risk(Kind::Reported).steps(PUSH, true), 15);
        assert!(risk(Kind::Farm).none(FOOT));
    }

    #[test]
    fn a_note_shuts_a_way_only_where_it_means_walkers_or_riders_now() {
        let modes = |text| reported([("note", text)].into_iter()).map(|(modes, _)| modes);
        assert_eq!(modes("Der Weg ist gesperrt! Die Brücken wurden demontiert."), Some(BIKE | FOOT | PUSH));
        assert_eq!(modes("Für Radfahrer gesperrt"), Some(BIKE));
        assert_eq!(modes("Path closed to cyclists and pedestrians"), Some(BIKE | FOOT | PUSH));
        for text in [
            "Für Kfz gesperrt",
            "schmale Stufen, für Pferde nicht passierbar",
            "bei Nässe fast unpassierbar",
            "Umleitung wegen Sperrung",
            "Is this path closed? Trail closed?",
            "schmal",
        ] {
            assert_eq!(modes(text), None, "{text}");
        }
        assert_eq!(reported([("name", "Gesperrt")].into_iter()), None);
        assert!(overgrown(&Tags::from_pairs([("description", "fast völlig zugewachsen")])));
        assert!(!overgrown(&Tags::from_pairs([("obstacle", "no")])));
    }
}
