//! The cost of a way for a walker. A signed trail is where people chose to walk, so it takes away
//! most of the dislike of a class; nothing takes the traffic of a road away.
use crate::{
    road_bike::tag,
    source::Tags,
    suitability::{overgrown, requires_equipment},
    traffic,
};
use planner_router::{
    cost::CostBasis,
    model::{Profile, Road, Surface, Weighting},
};

/// What a metre of signed trail costs beside a metre of the same way without a sign.
const SIGNED: f64 = 0.8;
/// The share of the class dislike that stays on a signed street, and on a signed road with traffic.
const SIGNED_STREET: f64 = 0.25;
const SIGNED_TRAFFIC: f64 = 0.7;
/// `informal=yes`: a trodden line that nobody maintains.
const INFORMAL: f64 = 1.6;
/// The factor of a mountain path of T2 or T3 on a signed trail. Long trails have such stretches, and
/// the sign says that walkers take them.
const SIGNED_MOUNTAIN: f64 = 1.1;

/// What the road is for a walker: its class preference, and whether it has traffic.
fn street(road: &Road, tags: &Tags, weights: &[f64; 7]) -> Option<(f64, bool)> {
    let class = *weights.get(usize::from(road.class))?;
    let highway = tag(tags, "highway");
    let highway = highway.strip_suffix("_link").unwrap_or(highway);
    let (preference, limit) = match highway {
        "trunk" | "primary" | "secondary" => (class, 80.0),
        "tertiary" => (3.0, 60.0),
        "unclassified" => (1.8, 30.0),
        "residential" | "living_street" | "road" => (1.8, 30.0),
        "service" => (1.7, 20.0),
        _ => return Some((class, false)),
    };
    let limit = traffic::limit(tags, road.reversed).unwrap_or(limit);
    if pavement(tags) {
        return Some((preference.min(if highway == "tertiary" { 2.0 } else { 3.0 }), false));
    }
    let through = matches!(highway, "trunk" | "primary" | "secondary" | "tertiary");
    let fast = limit > 50.0 && through;
    Some((if fast { preference * 1.5 } else { preference }, fast || through && limit > 30.0))
}

fn pavement(tags: &Tags) -> bool {
    matches!(tag(tags, "sidewalk"), "both" | "left" | "right" | "yes" | "separate")
        || ["sidewalk:both", "sidewalk:left", "sidewalk:right"]
            .iter()
            .any(|key| matches!(tag(tags, key), "yes" | "separate"))
}

/// The surface factor. A path with no surface tag is a path: only a track grade says more.
fn surface(road: &Road, tags: &Tags, weights: &[f64; 6]) -> f64 {
    use Surface::*;
    if road.surface != Unknown {
        return weights[road.surface as usize];
    }
    let plausible: &[Surface] = match tag(tags, "tracktype") {
        "grade1" => &[Paved, Compacted],
        "grade2" => &[Compacted, Gravel],
        "grade3" => &[Gravel, Dirt],
        "grade4" => &[Dirt],
        "grade5" => &[Dirt, Rough],
        _ => match road.class {
            0..=2 => &[Unknown, Paved],
            4 => &[Dirt],
            _ => &[Unknown],
        },
    };
    plausible.iter().map(|surface| weights[*surface as usize]).fold(0.0, f64::max)
}

/// `signed` is whether a hiking route follows the way. `None` for a way that needs equipment.
pub fn way(road: &Road, tags: &Tags, signed: bool, profile: &Profile) -> Option<CostBasis> {
    let Weighting::Weighted { surface: surfaces, road: weights, .. } = &profile.weighting else {
        return None;
    };
    if requires_equipment(tags) {
        return None;
    }
    let (mut preference, busy) = street(road, tags, weights)?;
    if road.class == 6 {
        return Some(CostBasis { factor: preference, fall: 0.0, ferry: true });
    }
    if signed {
        let kept = match road.class {
            _ if busy => SIGNED_TRAFFIC,
            1 | 2 => SIGNED_STREET,
            _ => 0.0,
        };
        preference = 1.0 + (preference - 1.0) * kept;
    }
    let grade = road.hiking_difficulty.unwrap_or(0).min(6);
    let difficulty = match grade {
        2 | 3 if signed => SIGNED_MOUNTAIN,
        _ => [1.0, 1.0, 1.3, 1.8, 2.5, 3.5, 5.0][usize::from(grade)],
    };
    let visibility = match tag(tags, "trail_visibility") {
        "intermediate" => 1.1,
        "bad" => 1.4,
        "horrible" => 1.8,
        "no" => 2.5,
        _ => 1.0,
    };
    let mut factor = surface(road, tags, surfaces) * preference * difficulty * visibility * overgrown(tags);
    if signed && !busy {
        factor *= SIGNED;
    } else if !signed && tags.contains("informal", "yes") {
        factor *= INFORMAL;
    }
    Some(CostBasis { factor, fall: 0.0, ferry: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::surface_class;
    use planner_router::model::{BIKE, FOOT, PUSH};

    fn factor(class: u8, pairs: &[(&str, &str)], signed: bool) -> f64 {
        graded(class, None, pairs, signed, "hiking").unwrap()
    }

    fn graded(
        class: u8,
        hiking_difficulty: Option<u8>,
        pairs: &[(&str, &str)],
        signed: bool,
        name: &str,
    ) -> Option<f64> {
        let tags = Tags::from_pairs(pairs.iter().copied());
        let surface = surface_class(tag(&tags, "surface"));
        let road =
            Road { class, surface, hiking_difficulty, access: BIKE | FOOT | PUSH, difficulty: 255, ..Road::default() };
        let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
        way(&road, &tags, signed, &profile).map(|basis| basis.factor)
    }

    #[test]
    fn a_path_with_no_surface_tag_is_no_worse_than_a_forest_road() {
        let path = factor(4, &[("highway", "path")], false);
        assert_eq!(path, factor(4, &[("highway", "path"), ("surface", "ground")], false));
        assert!(path < factor(3, &[("highway", "track"), ("tracktype", "grade2")], false));
        assert!(path < factor(4, &[("highway", "path"), ("informal", "yes")], false));
        assert!(path < factor(4, &[("highway", "path"), ("obstacle", "vegetation")], false));
    }

    #[test]
    fn a_sign_makes_a_trail_cheaper_and_leaves_the_traffic_of_a_road() {
        let share = |class, pairs: &[(&str, &str)]| factor(class, pairs, true) / factor(class, pairs, false);
        let path = share(4, &[("highway", "path")]);
        assert!((path - SIGNED).abs() < 1e-9);
        assert!(share(1, &[("highway", "residential")]) < path);
        let main = share(2, &[("highway", "primary"), ("maxspeed", "80")]);
        assert!(main > SIGNED_TRAFFIC && main < 1.0);
    }

    #[test]
    fn a_road_costs_by_its_traffic_and_its_pavement() {
        let road = |pairs: &[(&str, &str)]| factor(1, pairs, false);
        let tertiary = |more: &[(&'static str, &'static str)]| road(&[&[("highway", "tertiary")], more].concat());
        let slow = tertiary(&[("maxspeed", "30")]);
        assert!(road(&[("highway", "residential")]) < slow);
        assert!(slow < tertiary(&[("maxspeed", "80")]));
        assert_eq!(tertiary(&[]), tertiary(&[("maxspeed", "80")]));
        assert_eq!(road(&[("highway", "unclassified")]), road(&[("highway", "residential")]));
        assert!(tertiary(&[("maxspeed", "80"), ("sidewalk", "right")]) < slow);
        assert_eq!(road(&[("highway", "unclassified"), ("maxspeed", "50")]), road(&[("highway", "residential")]));
    }

    #[test]
    fn grade_visibility_and_equipment_count_and_smoothness_does_not() {
        let path = [("highway", "path")];
        let mut previous = 0.0;
        for grade in 1..=6 {
            let next = graded(4, Some(grade), &path, false, "hiking/alpine").unwrap();
            assert!(next > previous, "{grade}");
            previous = next;
        }
        // A sign takes most of the cost of T3 away, and none of T4.
        let gain = |grade| {
            let cost = |signed| graded(4, Some(grade), &path, signed, "hiking/alpine").unwrap();
            cost(true) / cost(false)
        };
        assert!(gain(3) < 0.6 && (gain(4) - SIGNED).abs() < 1e-9);
        let tagged = |key, value| graded(4, None, &[path[0], (key, value)], false, "hiking");
        assert!(tagged("trail_visibility", "no") > tagged("trail_visibility", "bad"));
        assert_eq!(tagged("smoothness", "impassable"), graded(4, None, &path, false, "hiking"));
        assert_eq!(tagged("via_ferrata_scale", "2"), None);
        assert!(tagged("via_ferrata_scale", "0").is_some());
    }
}
