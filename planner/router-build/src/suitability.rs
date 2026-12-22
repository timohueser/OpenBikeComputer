//! Physical suitability of a way for the weighted cycling profiles, from its OSM surface, smoothness,
//! tracktype, difficulty and traffic. The coefficients are preferences, not measured speeds.
use crate::{country::Country, osm::surface_class, risk, road_bike::tag, source::Tags, traffic};
use planner_router::{
    cost::CostBasis,
    model::{Profile, Road, Surface, Weighting, PUSH},
};

pub struct Suitability {
    pub basis: CostBasis,
    /// The physical and traffic part of `basis.factor`; a signed route discounts only its surface
    /// part, by `relief`.
    pub minimum_factor: f64,
    /// Both factors take this factor on a signed cycle route or a way made for cycling, where the
    /// rider cycles: the surface part then counts only its `surface_share` above 1.
    pub relief: f64,
}

#[derive(Clone, Copy)]
enum Family {
    Touring,
    Gravel,
    Mtb,
}

/// The metres of asphalt that a touring or gravel rider takes to avoid each metre of height on a path
/// that falls steeper than `cost::STEEP` and says nothing about bikes: it is a hiking trail, no way
/// down with a bike.
const TRAIL_FALL: f64 = 120.0;

/// The preference factor of a small country road, which has few cars and leads through the open.
const QUIET: f64 = 1.2;

/// The share of the surface cost above 1 that a family pays on a signed cycle route or a way made
/// for cycling. The owner chose a tenth for touring: there a gravel path costs little more than
/// asphalt, and with a half or a quarter the prototype of the route-quality tracker still left the
/// designated path along a river for the road.
fn surface_share(family: Family) -> f64 {
    match family {
        Family::Touring => 0.1,
        _ => 1.0,
    }
}

/// Whether the tags say that the way is made for cycling: a cycleway, or a path, footway or track
/// designated for bikes.
pub fn made_for_cycling(tags: &Tags) -> bool {
    match tag(tags, "highway") {
        "cycleway" => true,
        "path" | "footway" | "track" => tag(tags, "bicycle") == "designated",
        _ => false,
    }
}

pub fn way(road: &Road, tags: &Tags, country: Country, profile: &Profile) -> Option<Suitability> {
    let Weighting::Weighted { surface, road: weights, .. } = &profile.weighting else {
        return None;
    };
    if requires_equipment(tags) {
        return None;
    }
    let family = match profile.name.split('/').next().unwrap_or("") {
        "mtb" => Family::Mtb,
        "gravel" => Family::Gravel,
        _ => Family::Touring,
    };
    let ferry = road.class == 6;
    let pushing = profile.mode(road) == PUSH;
    // A shared foot and cycle path is no trail for a rider, and a paved path that the rider may
    // ride rolls as a track; a difficulty grade makes either a trail.
    let ungraded = road.class == 4
        && matches!(tag(tags, "highway"), "path" | "footway")
        && road.mtb_scale().is_none()
        && road.hiking_difficulty.is_none();
    let class = if ungraded && made_for_cycling(tags) {
        0
    } else if ungraded && !pushing && road.surface == Surface::Paved {
        3
    } else {
        road.class
    };
    let (mut minimum_factor, mut relief) = (1.0, 1.0);
    if !ferry {
        let rolling = smoothness(tag(tags, "smoothness"), family)?.max(tracktype(tag(tags, "tracktype"), family));
        let grade = usize::from(road.mtb_scale().unwrap_or(0).min(6));
        let mtb: f64 = match family {
            Family::Touring => [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0][grade],
            Family::Gravel => [1.0, 1.35, 1.8, 2.5, 3.5, 4.5, 6.0][grade],
            _ => [1.0, 1.15, 1.5, 2.0, 3.0, 4.0, 5.0][grade],
        };
        // SAC grades foot travel, but a mountain hiking path still warns of hard bike passage.
        let difficulty = mtb.max(if road.hiking_difficulty.is_some_and(|d| d >= 2) { 1.5 } else { 1.0 });
        let rolled = surface_factor(road, class, tags, surface) * rolling;
        relief = (1.0 + (rolled - 1.0) * surface_share(family)) / rolled;
        minimum_factor = rolled * difficulty * overgrown(tags) * if pushing { 4.0 } else { 1.0 };
    }
    let mut preference = *weights.get(class as usize)?;
    if tag(tags, "highway") == "unclassified" {
        preference = preference.min(QUIET);
    }
    if !pushing && !ferry {
        // A cycle track takes the dislike of a main road away, a lane part of it.
        if road.class == 2 {
            let exposure = match traffic::protection(tags, road.reversed, country) {
                traffic::Protection::None => 1.0,
                traffic::Protection::Lane => 0.65,
                traffic::Protection::Track => 0.0,
            };
            preference = 1.0 + (preference - 1.0) * exposure;
        }
        minimum_factor *= 1.0 + 0.6 * traffic::stress(tags, road.reversed, country);
    }
    let trail = class == 4
        && road.surface != Surface::Paved
        && road.mtb_scale().is_none()
        && tag(tags, "tracktype").is_empty()
        && !made_for_cycling(tags)
        && !matches!(family, Family::Mtb);
    let fall = if trail { TRAIL_FALL * surface[Surface::Paved as usize] } else { 0.0 };
    Some(Suitability {
        basis: CostBasis { factor: minimum_factor * preference.max(1.0), fall, ferry },
        minimum_factor,
        relief,
    })
}

/// The factor of a way that plants or fallen trees block in part.
pub fn overgrown(tags: &Tags) -> f64 {
    if risk::overgrown(tags) {
        1.5
    } else {
        1.0
    }
}

/// A via ferrata needs equipment that no profile carries.
pub fn requires_equipment(tags: &Tags) -> bool {
    tag(tags, "highway") == "via_ferrata"
        || matches!(tag(tags, "via_ferrata"), "yes" | "designated")
        || !matches!(tag(tags, "via_ferrata_scale"), "" | "0" | "no")
}

/// Setts, metal and wood roll as a compacted surface and cobbles as gravel, not as rock or sand.
fn built(surface: &str) -> Option<Surface> {
    match surface {
        "sett" | "cobblestone:flattened" | "metal" | "metal_grid" | "wood" => Some(Surface::Compacted),
        "cobblestone" | "unhewn_cobblestone" => Some(Surface::Gravel),
        _ => None,
    }
}

/// The surface class that the cost reads for `road`, whose class for the profile is
/// `class`. It differs from the class of the import, which the package stores and the planner
/// shows.
fn cost_surface(road: &Road, class: u8, tags: &Tags) -> Surface {
    use Surface::*;
    let rolling = |value: &str, import: Surface| built(value).unwrap_or(import);
    let graded = matches!(tag(tags, "tracktype"), "grade1" | "grade2" | "grade3" | "grade4" | "grade5");
    match tag(tags, "surface") {
        // `unpaved` names no material, so the track grade says more.
        "unpaved" if graded => Unknown,
        // A solid track is firm, also where its material is earth.
        "dirt" | "earth" | "ground" if matches!(tag(tags, "tracktype"), "grade1" | "grade2") => Gravel,
        "" if road.surface == Unknown => {
            let lane = tag(tags, "cycleway:surface");
            match rolling(lane, surface_class(lane)) {
                // A cycleway with no word on its surface or firmness is paved.
                Unknown if class == 0 && !graded => Paved,
                surface => surface,
            }
        }
        value => rolling(value, road.surface),
    }
}

/// `class` is the class of `road` for the profile.
fn surface_factor(road: &Road, class: u8, tags: &Tags, weights: &[f64; 6]) -> f64 {
    let known = cost_surface(road, class, tags);
    use Surface::*;
    if known != Unknown {
        // Nobody rides a gravel bike to find setts and planks, so they never cost less than asphalt.
        let material = if tag(tags, "surface").is_empty() { "cycleway:surface" } else { "surface" };
        let least = built(tag(tags, material)).map_or(0.0, |_| weights[Paved as usize]);
        return weights[known as usize].max(least);
    }
    // A track grade describes firmness, not material, so the less favourable material counts.
    let plausible: &[Surface] = match tag(tags, "tracktype") {
        "grade1" => &[Paved, Compacted],
        "grade2" => &[Compacted, Gravel],
        "grade3" => &[Gravel, Dirt],
        "grade4" => &[Dirt],
        "grade5" => &[Dirt, Rough],
        _ => match class {
            0..=2 => &[Unknown, Paved],
            3 => &[Unknown, Gravel, Dirt],
            // S0 is solid gravel or earth without expected rocks, roots or steps.
            4 if road.mtb_scale() == Some(0) => &[Unknown, Gravel, Dirt],
            4 => &[Unknown, Dirt, Rough],
            _ => &[Unknown],
        },
    };
    plausible.iter().map(|surface| weights[*surface as usize]).fold(0.0, f64::max)
}

/// `None` for an impassable way.
fn smoothness(value: &str, family: Family) -> Option<f64> {
    let grade = match value {
        "intermediate" => 1,
        "bad" => 2,
        "very_bad" => 3,
        "horrible" => 4,
        "very_horrible" => 5,
        "impassable" => return None,
        _ => 0,
    };
    Some(match family {
        Family::Touring => [1.0, 1.15, 1.6, 2.5, 4.0, 6.0][grade],
        Family::Gravel => [1.0, 1.05, 1.25, 1.8, 3.0, 5.0][grade],
        _ => [1.0, 1.0, 1.1, 1.35, 1.75, 2.5][grade],
    })
}

fn tracktype(value: &str, family: Family) -> f64 {
    let grade = match value {
        "grade2" => 1,
        "grade3" => 2,
        "grade4" => 3,
        "grade5" => 4,
        _ => 0,
    };
    match family {
        Family::Touring => [1.0, 1.05, 1.2, 1.5, 2.0][grade],
        Family::Gravel => [1.0, 1.0, 1.1, 1.3, 1.6][grade],
        Family::Mtb => [1.0, 1.0, 1.05, 1.1, 1.2][grade],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use planner_router::model::{BIKE, FOOT};

    fn road() -> Road {
        Road {
            from: 0,
            to: 1,
            way: 1,
            reversed: false,
            length_m: 100,
            ascent_m: 0,
            descent_m: 0,
            surface: Surface::Compacted,
            class: 3,
            access: BIKE | FOOT | PUSH,
            difficulty: 255,
            hiking_difficulty: None,
            structure: false,
            shape: vec![],
        }
    }

    fn tags(pairs: &[(&str, &str)]) -> Tags<'static> {
        Tags::from_pairs(pairs.iter().copied())
    }

    fn floor(road: &Road, tags: &Tags, name: &str) -> Option<f64> {
        let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
        way(road, tags, Country::default(), &profile).map(|s| s.minimum_factor)
    }

    #[test]
    fn rolling_evidence_is_progressive_and_good_tags_do_not_erase_bad_evidence() {
        for name in ["touring", "gravel", "mtb"] {
            let base = floor(&road(), &Tags::default(), name).unwrap();
            let mut previous = base;
            for smoothness in ["intermediate", "bad", "very_bad", "horrible", "very_horrible"] {
                let next = floor(&road(), &tags(&[("smoothness", smoothness)]), name).unwrap();
                assert!(next >= previous);
                previous = next;
            }
            assert!(floor(&road(), &tags(&[("smoothness", "impassable")]), name).is_none());
            let poor = tags(&[("tracktype", "grade5"), ("smoothness", "excellent")]);
            assert!(floor(&road(), &poor, name).unwrap() > base);
            // Variants keep the physical penalties.
            for variant in Profile::presets().iter().filter(|p| p.name.starts_with(&format!("{name}/"))) {
                assert_eq!(floor(&road(), &poor, &variant.name), floor(&road(), &poor, name));
            }
        }
    }

    #[test]
    fn unknown_material_uses_track_grade_without_inventing_pavement() {
        for name in ["touring", "gravel", "mtb"] {
            let unknown = Road { surface: Surface::Unknown, ..road() };
            let firm = floor(&unknown, &tags(&[("tracktype", "grade1")]), name).unwrap();
            assert!(floor(&unknown, &tags(&[("tracktype", "grade5")]), name).unwrap() > firm);
            // A gravel bike likes a track that may be gravel better than one that may be asphalt.
            assert_eq!(floor(&unknown, &Tags::default(), name).unwrap() >= firm, name != "gravel");
            assert!(firm >= floor(&Road { surface: Surface::Paved, ..road() }, &Tags::default(), name).unwrap());
        }
    }

    #[test]
    fn each_permitted_grade_costs_more_than_the_one_below() {
        for (name, top) in [("touring", 1), ("gravel", 1), ("mtb/technical", 6)] {
            let mut previous = 0.0;
            for grade in 0..=top {
                let graded = Road { difficulty: grade, ..road() };
                let factor = floor(&graded, &Tags::default(), name).unwrap();
                assert!(factor > previous, "{name} {grade}");
                previous = factor;
            }
        }
    }

    #[test]
    fn a_shared_path_costs_a_rider_as_a_cycleway_unless_it_has_a_difficulty_grade() {
        let path = Road { surface: Surface::Unknown, class: 4, ..road() };
        let (shared, plain) = ([("highway", "path"), ("bicycle", "designated")], [("highway", "path")]);
        let cycleway = factor(&Road { class: 0, ..path.clone() }, &[("highway", "cycleway")], "touring");
        assert_eq!(factor(&path, &shared, "touring"), cycleway);
        let graded = Road { difficulty: 1, ..path };
        assert_eq!(factor(&graded, &shared, "touring"), factor(&graded, &plain, "touring"));
    }

    #[test]
    fn a_cycle_track_takes_the_main_road_dislike_away_and_a_lane_part_of_it() {
        let main = Road { surface: Surface::Paved, class: 2, ..road() };
        let primary = [("highway", "primary"), ("maxspeed", "80")];
        let factor = |pairs: &[(&str, &str)]| {
            let profile = Profile::presets().into_iter().find(|p| p.name == "touring").unwrap();
            way(&main, &tags(pairs), Country::default(), &profile).unwrap()
        };
        let exposed = factor(&primary);
        let lane = factor(&[&primary[..], &[("cycleway:right", "lane")]].concat());
        let track = factor(&[&primary[..], &[("cycleway:right", "track")]].concat());
        assert!(lane.basis.factor > lane.minimum_factor && lane.basis.factor < exposed.basis.factor);
        assert_eq!(track.basis.factor, track.minimum_factor);
        assert!(track.minimum_factor < lane.minimum_factor && track.minimum_factor > 1.0);
    }

    /// The factor of `road` with the tags `pairs`.
    fn factor(road: &Road, pairs: &[(&str, &str)], name: &str) -> f64 {
        let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
        way(road, &tags(pairs), Country::default(), &profile).unwrap().basis.factor
    }

    #[test]
    fn a_cycling_cost_reads_stone_metal_wood_and_unpaved_by_how_they_roll() {
        // The road has the surface class of the import of its `surface` tag.
        let cost = |surface: &'static str, more: &[(&'static str, &'static str)], name| {
            let road = Road { surface: surface_class(surface), ..road() };
            let surface: &[_] = if surface.is_empty() { &[] } else { &[("surface", surface)] };
            factor(&road, &[&[("highway", "track")], surface, more].concat(), name)
        };
        for name in ["touring", "gravel", "mtb"] {
            let paved = cost("asphalt", &[], name);
            let compacted = cost("compacted", &[], name).max(paved);
            for surface in ["sett", "cobblestone:flattened", "metal", "metal_grid", "wood"] {
                assert_eq!(cost(surface, &[("smoothness", "good")], name), compacted, "{name} {surface}");
            }
            for surface in ["cobblestone", "unhewn_cobblestone"] {
                assert_eq!(cost(surface, &[], name), cost("gravel", &[], name).max(paved), "{name} {surface}");
            }
            let grade2 = [("tracktype", "grade2")];
            // Earth on a solid track is firm.
            assert_eq!(cost("dirt", &grade2, name), cost("gravel", &grade2, name), "{name}");
            assert_eq!(cost("unpaved", &grade2, name), cost("", &grade2, name), "{name}");
            assert_eq!(cost("unpaved", &[], name), cost("dirt", &[], name), "{name}");
        }
    }

    #[test]
    fn a_way_with_no_surface_tag_takes_the_surface_of_its_cycleway_and_a_cycleway_is_paved() {
        let unknown = |class| Road { surface: Surface::Unknown, class, ..road() };
        let paved = |class| Road { surface: Surface::Paved, class, ..road() };
        let path = [("highway", "path")];
        // The class preference of a paved path follows the surface class of the import.
        let lane = tags(&[&path[..], &[("cycleway:surface", "asphalt")]].concat());
        assert_eq!(floor(&unknown(4), &lane, "touring"), floor(&paved(4), &tags(&path), "touring"));
        assert!(floor(&unknown(4), &tags(&path), "touring") > floor(&unknown(4), &lane, "touring"));
        let cycleway = [("highway", "cycleway")];
        assert_eq!(factor(&unknown(0), &cycleway, "touring"), factor(&paved(0), &cycleway, "touring"));
        let planks = [&cycleway[..], &[("cycleway:surface", "wood")]].concat();
        assert_eq!(
            factor(&unknown(0), &planks, "gravel/more-gravel"),
            factor(&paved(0), &cycleway, "gravel/more-gravel")
        );
        // A shared path counts as a cycleway; a track grade is a word on the surface.
        let shared = [("highway", "path"), ("bicycle", "designated")];
        assert_eq!(factor(&unknown(4), &shared, "touring"), factor(&paved(0), &cycleway, "touring"));
        let graded = [&cycleway[..], &[("tracktype", "grade3")]].concat();
        assert!(factor(&unknown(0), &graded, "touring") > factor(&paved(0), &graded, "touring"));
    }

    #[test]
    fn a_paved_path_that_the_rider_may_ride_has_the_class_of_a_track_unless_it_has_a_difficulty_grade() {
        let asphalt = [("highway", "path"), ("surface", "asphalt"), ("foot", "yes")];
        let path = Road { surface: Surface::Paved, class: 4, ..road() };
        let track = Road { class: 3, ..path.clone() };
        let graded = Road { difficulty: 1, ..path.clone() };
        for name in ["touring", "gravel"] {
            assert_eq!(factor(&path, &asphalt, name), factor(&track, &[("highway", "track")], name), "{name}");
            let trail = factor(&Road { difficulty: 0, ..path.clone() }, &asphalt, name);
            assert!(trail > factor(&path, &asphalt, name), "{name}");
            assert!(factor(&graded, &asphalt, name) > trail, "{name}");
            // Pushing along a paved footway stays the cost of a path.
            let pushed = Road { access: FOOT | PUSH, ..path.clone() };
            let pushed_track = Road { access: FOOT | PUSH, ..track.clone() };
            assert!(factor(&pushed, &asphalt, name) > factor(&pushed_track, &[("highway", "track")], name), "{name}");
        }
    }
}
