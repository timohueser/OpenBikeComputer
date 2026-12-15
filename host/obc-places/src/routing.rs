//! Routable source ways and their byte classification, before graph construction.

pub mod access;

/// Map an OSM `highway=*` value to its highway class (5-bit). `None` for a value that carries no
/// class, including `motorway`, which is always bike-illegal, and `trunk`, which [`classify`]
/// handles separately (class 13, only with `bicycle=yes`).
fn highway_class(highway: &str) -> Option<u8> {
    Some(match highway {
        "cycleway" | "cycleway_link" => 0,
        "path" | "path_link" => 1,
        "track" => 2,
        "footway" | "pedestrian" | "footway_link" => 3,
        "steps" => 4,
        "bridleway" | "bridleway_link" => 5,
        "living_street" | "living_street_link" => 6,
        "residential" => 7,
        "service" | "service_link" => 8,
        "unclassified" | "road" => 9,
        "tertiary" | "tertiary_link" => 10,
        "secondary" | "secondary_link" => 11,
        "primary" | "primary_link" => 12,
        // `trunk`/`trunk_link` are class 13, but only with `bicycle=yes` — see `classify`.
        _ => return None,
    })
}

/// Map an OSM `surface=*` value to its surface class (3-bit). Absent or unrecognized gives `0`.
fn surface_class(surface: Option<&str>) -> u8 {
    match surface {
        Some("paved" | "asphalt" | "concrete" | "paving_stones" | "concrete:plates" | "concrete:lanes") => 1,
        Some("compacted" | "fine_gravel") => 2,
        Some("gravel" | "pebblestone" | "unpaved") => 3,
        Some("ground" | "dirt" | "earth") => 4,
        Some("sand" | "mud") => 5,
        Some("cobblestone" | "sett" | "unhewn_cobblestone") => 6,
        Some("grass" | "grass_paver") => 7,
        _ => 0,
    }
}

/// Classify a way into its packed way-kind byte, or `None` if the way is not routable.
///
/// The byte is `kind = (surface_class << 5) | highway_class`, from the canonical [`highway_class`]
/// and [`surface_class`] tables that `obcm-map.md` mirrors. The device never sees raw tags: a
/// routing profile weights edges purely off this byte.
///
/// A way is not routable when any hard-exclude applies: `highway=motorway|motorway_link`;
/// `highway=trunk|trunk_link` unless `bicycle=yes`; `motorroad=yes`; `bicycle=no|use_sidepath`;
/// `access=no|private`. Everything else is kept, including `footway` and `steps`, which are legal to
/// walk a bike along, and `bicycle=dismount`. Preference rather than legality is the router's job.
pub fn classify<'a, I>(tags: I) -> Option<u8>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut highway: Option<&str> = None;
    let mut surface: Option<&str> = None;
    let mut bicycle: Option<&str> = None;
    let mut access: Option<&str> = None;
    let mut motorroad: Option<&str> = None;
    for (k, v) in tags {
        match k {
            "highway" => highway = Some(v),
            "surface" => surface = Some(v),
            "bicycle" => bicycle = Some(v),
            "access" => access = Some(v),
            "motorroad" => motorroad = Some(v),
            _ => {}
        }
    }

    // Hard bike-illegal excludes (checked before any class assignment).
    if matches!(access, Some("no") | Some("private")) {
        return None;
    }
    if motorroad == Some("yes") {
        return None;
    }
    if matches!(bicycle, Some("no") | Some("use_sidepath")) {
        return None;
    }

    let hclass = match highway? {
        // `trunk` is legal for bikes only when explicitly allowed, and is then its own class.
        "trunk" | "trunk_link" if bicycle == Some("yes") => 13,
        other => highway_class(other)?,
    };
    Some((surface_class(surface) << 5) | hclass)
}

/// [`RoutableWay::no_ride`]: a bike may not ride in the way's node order.
pub const NO_RIDE_FORWARD: u8 = 1;
/// [`RoutableWay::no_ride`]: a bike may not ride against the way's node order.
pub const NO_RIDE_BACKWARD: u8 = 2;

/// The same closed directions seen from the other end of the way.
pub fn reverse_no_ride(no_ride: u8) -> u8 {
    (no_ride & NO_RIDE_FORWARD) << 1 | (no_ride & NO_RIDE_BACKWARD) >> 1
}

/// The [`NO_RIDE_FORWARD`] and [`NO_RIDE_BACKWARD`] directions the bicycle one-way rule closes. A
/// one-way value the rules do not know closes both.
pub fn no_ride<'a>(get: impl Fn(&str) -> Option<&'a str>) -> u8 {
    match access::oneway(get, "bicycle") {
        access::Oneway::Both | access::Oneway::Reversible => 0,
        access::Oneway::Forward => NO_RIDE_BACKWARD,
        access::Oneway::Backward => NO_RIDE_FORWARD,
        access::Oneway::Unknown => NO_RIDE_FORWARD | NO_RIDE_BACKWARD,
    }
}

/// One routable way handed to the graph builder: the OSM node-id sequence, the matching µdeg
/// `(lon, lat)` coordinates in way order, the way's packed [`classify`] `kind`, and the directions
/// a one-way rule closes ([`no_ride`]). The caller filters before pushing, so `kind` is always a
/// real class and at least one direction is open.
#[derive(Debug, Clone)]
pub struct RoutableWay {
    pub node_ids: Vec<i64>,
    pub coords: Vec<(i32, i32)>,
    pub kind: u8,
    pub no_ride: u8,
}

#[cfg(test)]
mod tests {
    use super::classify;

    /// The class tables that `specs/obcm-map.md` mirrors, and the byte that packs them.
    #[test]
    fn a_way_packs_its_surface_and_highway_class() {
        let highways = [
            ("cycleway", 0),
            ("cycleway_link", 0),
            ("path", 1),
            ("path_link", 1),
            ("track", 2),
            ("footway", 3),
            ("pedestrian", 3),
            ("footway_link", 3),
            ("steps", 4),
            ("bridleway", 5),
            ("bridleway_link", 5),
            ("living_street", 6),
            ("living_street_link", 6),
            ("residential", 7),
            ("service", 8),
            ("service_link", 8),
            ("unclassified", 9),
            ("road", 9),
            ("tertiary", 10),
            ("tertiary_link", 10),
            ("secondary", 11),
            ("secondary_link", 11),
            ("primary", 12),
            ("primary_link", 12),
        ];
        for (highway, class) in highways {
            assert_eq!(classify([("highway", highway)]), Some(class), "{highway}");
        }
        let surfaces = [
            ("asphalt", 1),
            ("concrete:lanes", 1),
            ("compacted", 2),
            ("fine_gravel", 2),
            ("gravel", 3),
            ("unpaved", 3),
            ("ground", 4),
            ("sand", 5),
            ("sett", 6),
            ("grass", 7),
            ("moon_dust", 0),
        ];
        for (surface, class) in surfaces {
            assert_eq!(classify([("highway", "track"), ("surface", surface)]), Some(class << 5 | 2), "{surface}");
        }
        assert_eq!(classify([("highway", "path"), ("surface", "gravel")]), Some(0x61));
    }

    #[test]
    fn a_way_closed_to_bicycles_is_not_routable() {
        let closed: [&[(&str, &str)]; 14] = [
            &[("highway", "construction")],
            &[("highway", "raceway")],
            &[("natural", "water")],
            &[("highway", "trunk")],
            &[("highway", "trunk_link")],
            &[("highway", "motorway")],
            &[("highway", "motorway_link")],
            &[("highway", "motorway"), ("bicycle", "yes")],
            &[("highway", "cycleway"), ("bicycle", "no")],
            &[("highway", "path"), ("bicycle", "use_sidepath")],
            &[("highway", "primary"), ("motorroad", "yes")],
            &[("highway", "service"), ("access", "private")],
            &[("highway", "path"), ("access", "no")],
            &[("highway", "trunk"), ("bicycle", "no")],
        ];
        for tags in closed {
            assert_eq!(classify(tags.iter().copied()), None, "{tags:?}");
        }
        let open: [(&[(&str, &str)], u8); 5] = [
            // `trunk` is its own class, and only where bicycles are explicitly allowed.
            (&[("highway", "trunk"), ("bicycle", "yes")], 13),
            (&[("highway", "trunk_link"), ("bicycle", "yes")], 13),
            (&[("highway", "footway"), ("bicycle", "dismount")], 3),
            (&[("highway", "track"), ("access", "permissive")], 2),
            (&[("highway", "cycleway"), ("access", "destination")], 0),
        ];
        for (tags, class) in open {
            assert_eq!(classify(tags.iter().copied()), Some(class), "{tags:?}");
        }
    }
}
