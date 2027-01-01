//! Road exposure preferences from mapped cycle facilities, speed limits and lane counts.
use crate::{
    country::Country,
    source::{self, Tags},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Protection {
    None,
    Lane,
    Track,
}

/// A main road with a tagged limit up to this is slow.
pub const SLOW_KMH: f64 = 50.0;

/// Whether a facility with one of `values` runs in the travel direction.
fn runs(tags: &Tags, values: &[&str], reversed: bool, country: Country) -> bool {
    // `source::cycleway` sees only these values.
    source::cycleway(
        |key| {
            let value = tags.get(key);
            match key {
                "cycleway" | "cycleway:left" | "cycleway:right" | "cycleway:both" => {
                    value.filter(|value| values.contains(value))
                }
                _ => value,
            }
        },
        reversed,
        country.left_hand(),
    )
}

/// The best cycle facility in the travel direction.
pub fn protection(tags: &Tags, reversed: bool, country: Country) -> Protection {
    if runs(tags, &["track", "opposite_track"], reversed, country) {
        Protection::Track
    } else if runs(tags, &["lane", "opposite_lane"], reversed, country) {
        Protection::Lane
    } else {
        Protection::None
    }
}

/// A bounded preference from 0 to 1, not a measured traffic volume or collision risk.
pub fn stress(tags: &Tags, reversed: bool, country: Country) -> f64 {
    let get = |key: &str| tags.get(key).unwrap_or("");
    let highway = get("highway");
    let highway = highway.strip_suffix("_link").unwrap_or(highway);
    let (default_speed, context) = match highway {
        "motorway" | "trunk" => (90.0, 0.2),
        "primary" => (70.0, 0.15),
        "secondary" => (60.0, 0.1),
        "tertiary" => (50.0, 0.05),
        "unclassified" => (50.0, 0.0),
        "residential" => (30.0, 0.0),
        "service" => (20.0, 0.0),
        "living_street" => (10.0, 0.0),
        _ => return 0.0,
    };
    if get("route") == "ferry" {
        return 0.0;
    }
    // On a small road a high limit says that the road is free, not that many cars use it.
    let most = match highway {
        "motorway" | "trunk" | "primary" | "secondary" => f64::INFINITY,
        "tertiary" => 50.0,
        _ => 30.0,
    };
    let speed = limit(tags, reversed).unwrap_or(default_speed).min(most);
    let lanes = match get(if reversed { "lanes:backward" } else { "lanes:forward" }).parse::<u8>() {
        Ok(3..) => 0.2,
        Ok(2) => 0.15,
        Ok(_) => 0.0,
        Err(_) => match get("lanes").parse::<u8>() {
            Ok(4..) => 0.15,
            Ok(3) => 0.08,
            _ => 0.0,
        },
    };
    let exposure = ((speed - 20.0).max(0.0) / 100.0 + context + lanes).clamp(0.0, 1.0);
    exposure
        * match protection(tags, reversed, country) {
            Protection::None => 1.0,
            Protection::Lane => 0.7,
            Protection::Track => 0.25,
        }
}

/// The tagged speed limit in the travel direction.
pub fn limit(tags: &Tags, reversed: bool) -> Option<f64> {
    let get = |key: &str| tags.get(key).and_then(speed);
    get(if reversed { "maxspeed:backward" } else { "maxspeed:forward" }).or_else(|| get("maxspeed"))
}

/// From 0 to 1, how much fast traffic passes a rider with no lane of their own. The class says how
/// many cars use a road; its limit only whether they are fast.
pub fn exposure(tags: &Tags, reversed: bool, country: Country) -> f64 {
    let highway = tags.get("highway").unwrap_or("");
    let (volume, default) = match highway.strip_suffix("_link").unwrap_or(highway) {
        "trunk" => (1.0, 80.0),
        "primary" => (0.75, 80.0),
        "secondary" => (0.375, 80.0),
        "tertiary" => (0.05, 60.0),
        _ => return 0.0,
    };
    if protection(tags, reversed, country) != Protection::None {
        return 0.0;
    }
    volume * ((limit(tags, reversed).unwrap_or(default) - SLOW_KMH) / 20.0).clamp(0.0, 1.0)
}

/// The tagged limit, above `SLOW_KMH`, of a main road with no mapped place for a rider: in the
/// travel direction no cycle lane or track, no `cycleway=shoulder` and no bus lane for cyclists,
/// and no path beside the road. A road without a tagged limit gives `None`, because nothing says
/// that it is fast.
pub fn exposed(tags: &Tags, reversed: bool, country: Country) -> Option<f64> {
    let highway = tags.get("highway")?;
    if !matches!(highway.strip_suffix("_link").unwrap_or(highway), "trunk" | "primary" | "secondary") {
        return None;
    }
    let limit = limit(tags, reversed).filter(|&limit| limit > SLOW_KMH)?;
    let direction = if reversed { "bicycle:backward" } else { "bicycle:forward" };
    let place = protection(tags, reversed, country) != Protection::None
        || runs(tags, &["shoulder", "share_busway"], reversed, country)
        // A path of its own way may have two directions, so its side does not matter.
        || ["cycleway", "cycleway:left", "cycleway:right", "cycleway:both"].iter().any(|key| tags.contains(key, "separate"))
        || ["bicycle", direction].iter().any(|key| {
            matches!(tags.get(key), Some("use_sidepath" | "optional_sidepath"))
        });
    (!place).then_some(limit)
}

/// A numeric limit in km/h or mph; a zone code such as `DE:urban` is unknown.
pub(crate) fn speed(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, scale) = match value.strip_suffix("mph") {
        Some(number) => (number, 1.609_344),
        None => (value.strip_suffix("km/h").unwrap_or(value), 1.0),
    };
    let speed = number.trim().parse::<f64>().ok()? * scale;
    (speed.is_finite() && speed > 0.0 && speed <= 300.0).then_some(speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags<'static> {
        Tags::from_pairs(pairs.iter().copied())
    }

    #[test]
    fn a_big_road_is_busy_and_a_small_one_is_not_whatever_its_limit() {
        let world = Country::default();
        let at = |highway, limit| tags(&[("highway", highway), ("maxspeed", limit)]);
        for (highway, most) in [("unclassified", "30"), ("residential", "30"), ("tertiary", "50")] {
            assert_eq!(
                stress(&at(highway, "100"), false, world),
                stress(&at(highway, most), false, world),
                "{highway}"
            );
        }
        let busy = |highway| exposure(&at(highway, "100"), false, world);
        assert_eq!(busy("unclassified"), 0.0);
        assert!(busy("tertiary") < 0.1 && busy("secondary") > 0.3 && busy("primary") > busy("secondary"));
        assert_eq!(exposure(&at("primary", "50"), false, world), 0.0);
        let lane = tags(&[("highway", "primary"), ("maxspeed", "100"), ("cycleway", "lane")]);
        assert_eq!(exposure(&lane, false, world), 0.0);
    }

    #[test]
    fn a_fast_main_road_is_exposed_where_nothing_mapped_gives_the_rider_a_place() {
        let world = Country::default();
        let road = |highway, limit, more: &[(&str, &str)]| {
            tags(&[&[("highway", highway), ("maxspeed", limit)], more].concat())
        };
        let both = |tags: &Tags| [false, true].map(|reversed| exposed(tags, reversed, world));
        assert_eq!(both(&road("primary_link", "80", &[])), [Some(80.0); 2]);
        assert_eq!(both(&road("trunk", "100", &[("maxspeed:backward", "50")])), [Some(100.0), None]);
        // 30 mph is a limit in a town, and an unknown limit says nothing.
        for (highway, limit) in [("secondary", "30 mph"), ("secondary", "DE:rural"), ("tertiary", "100")] {
            assert_eq!(both(&road(highway, limit, &[])), [None; 2], "{highway} {limit}");
        }
        for facility in ["lane", "track", "shoulder", "share_busway"] {
            assert_eq!(both(&road("primary", "80", &[("cycleway:right", facility)])), [None, Some(80.0)], "{facility}");
        }
        assert_eq!(both(&road("primary", "80", &[("cycleway:left", "separate")])), [None; 2]);
        assert_eq!(both(&road("primary", "80", &[("bicycle", "optional_sidepath")])), [None; 2]);
        assert_eq!(both(&road("primary", "80", &[("cycleway", "shared_lane")])), [Some(80.0); 2]);
        assert_eq!(both(&road("primary", "80", &[("bicycle:backward", "use_sidepath")])), [Some(80.0), None]);
    }

    #[test]
    fn exposure_follows_speed_lanes_facilities_and_direction() {
        let world = Country::default();
        // A later pair replaces the value of its key.
        let mut pairs = vec![("highway", "primary"), ("maxspeed", "30")];
        let low = stress(&tags(&pairs), false, world);
        pairs.push(("maxspeed", "60 mph"));
        let fast = stress(&tags(&pairs), false, world);
        assert!(fast > low);
        pairs.push(("lanes", "4"));
        let wide = stress(&tags(&pairs), false, world);
        assert!(wide > fast);
        pairs.push(("cycleway:right", "lane"));
        let lane = stress(&tags(&pairs), false, world);
        pairs.push(("cycleway:right", "track"));
        assert!(stress(&tags(&pairs), false, world) < lane && lane < wide);
        // The track runs on the right, so it does not protect the opposite direction.
        assert_eq!(stress(&tags(&pairs), true, world), wide);
        pairs.push(("maxspeed:backward", "20"));
        assert!(stress(&tags(&pairs), true, world) < wide);
        assert_eq!(speed("30 mph"), Some(48.28032));
        for unknown in ["signals", "DE:urban", "50;70", "NaN", "inf", "-30", "0"] {
            assert_eq!(speed(unknown), None, "{unknown}");
        }
        for highway in ["track", "path", "cycleway"] {
            assert_eq!(stress(&tags(&[("highway", highway), ("maxspeed", "90")]), false, world), 0.0);
        }
    }
}
