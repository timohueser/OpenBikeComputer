//! The place kind of an OSM object: the one rule from tags to the kinds that the place categories of
//! `planner/search/place-kinds.json` and the subtypes of the device map hold.

/// An object with the tag `key=value` is a place of `kind`. The first row whose tag the object has wins, so a hut
/// with a restaurant is a hut.
const KINDS: &[(&str, &str, &str)] = &[
    ("amenity", "drinking_water", "drinking_water"),
    ("man_made", "water_tap", "water_tap"),
    ("amenity", "water_point", "water_point"),
    ("natural", "spring", "spring"),
    ("amenity", "fountain", "fountain"),
    ("tourism", "camp_site", "campsite"),
    ("tourism", "caravan_site", "caravan_site"),
    ("tourism", "alpine_hut", "hut"),
    ("tourism", "wilderness_hut", "hut"),
    ("tourism", "hotel", "hotel"),
    ("tourism", "hostel", "hostel"),
    ("tourism", "guest_house", "guest_house"),
    ("tourism", "motel", "motel"),
    ("shop", "supermarket", "supermarket"),
    ("shop", "convenience", "convenience"),
    ("shop", "greengrocer", "greengrocer"),
    ("shop", "butcher", "butcher"),
    ("shop", "deli", "deli"),
    ("amenity", "marketplace", "marketplace"),
    ("amenity", "fuel", "fuel"),
    ("amenity", "restaurant", "restaurant"),
    ("amenity", "cafe", "cafe"),
    ("amenity", "fast_food", "fast_food"),
    ("amenity", "pub", "pub"),
    ("amenity", "biergarten", "biergarten"),
    ("amenity", "ice_cream", "ice_cream"),
    ("shop", "ice_cream", "ice_cream"),
    ("shop", "bakery", "bakery"),
    ("shop", "pastry", "pastry"),
    ("shop", "bicycle", "bike_shop"),
    ("amenity", "bicycle_repair_station", "repair_station"),
    ("railway", "station", "train_station"),
    ("railway", "halt", "train_station"),
    ("amenity", "ferry_terminal", "ferry"),
    ("aerialway", "station", "cable_car_station"),
    ("natural", "peak", "summit"),
    ("mountain_pass", "yes", "pass"),
    ("natural", "saddle", "pass"),
    ("amenity", "shelter", "shelter"),
    ("amenity", "toilets", "toilets"),
    ("amenity", "shower", "shower"),
    ("amenity", "public_bath", "shower"),
    ("amenity", "pharmacy", "pharmacy"),
    ("tourism", "picnic_site", "picnic_site"),
    ("tourism", "viewpoint", "viewpoint"),
];

/// Shelters with a roof over a table: a rest stop.
const REST_SHELTERS: [&str; 6] = ["picnic_shelter", "gazebo", "pavilion", "pergola", "roof", "sun_shelter"];
/// Shelters that give a rider no shelter, such as a bus shelter.
const OTHER_SHELTERS: [&str; 6] =
    ["public_transport", "field_shelter", "smoking", "changing_rooms", "parking", "wildlife_hide"];

/// Only a dedicated drinking-water amenity implies potability without a separate tag.
fn water_allowed(kind: &str, drinking: &str, legal: &str) -> bool {
    match kind {
        "drinking_water" | "water_tap" | "water_point" | "spring" | "fountain" => {
            legal != "no" && (drinking == "yes" || (kind == "drinking_water" && drinking.is_empty()))
        }
        _ => true,
    }
}

/// The tag that decides the kind of an object.
pub fn source_tag<'a>(tag: impl Fn(&str) -> &'a str) -> Option<(&'static str, &'static str)> {
    KINDS.iter().find(|&&(key, value, _)| tag(key) == value).map(|&(key, value, _)| (key, value))
}

/// The place kind of the object whose tag values `tag` gives (empty when it lacks the tag), or `None` for no place.
/// `on_lift` says that an `aerialway=station` lies on a line of [`rider_lift`].
///
/// Some kinds are no place category's, so that a place the rider cannot use gets a kind of its own:
/// `undrinkable_water`, `decorative_fountain`, `caravan_site` (also a camp site without tents), `fuel_no_shop`,
/// `lift_station` and `other_shelter`.
pub fn kind<'a>(tag: impl Fn(&str) -> &'a str, on_lift: bool) -> Option<&'static str> {
    let &(_, _, kind) = KINDS.iter().find(|&&(key, value, _)| tag(key) == value)?;
    Some(match kind {
        "fountain" if tag("drinking_water").is_empty() && tag("drinking_water:legal") != "no" => "decorative_fountain",
        _ if !water_allowed(kind, tag("drinking_water"), tag("drinking_water:legal")) => "undrinkable_water",
        "campsite" if tag("tents") == "no" => "caravan_site",
        "fuel" if tag("shop") == "no" || tag("automated") == "yes" => "fuel_no_shop",
        "cable_car_station" if !on_lift => "lift_station",
        "shelter" => match tag("shelter_type") {
            "basic_hut" => "hut",
            shelter if REST_SHELTERS.contains(&shelter) => "picnic_site",
            shelter if OTHER_SHELTERS.contains(&shelter) => "other_shelter",
            _ => "shelter",
        },
        kind => kind,
    })
}

/// A lift line that riders take: a cable car, gondola, mixed lift or chairlift open to the public. Many chairlifts
/// run all year; OSM cannot tell them from the ones that run in winter only. Drag lifts and goods lifts are none.
pub fn rider_lift<'a>(tag: impl Fn(&str) -> &'a str) -> bool {
    matches!(tag("aerialway"), "cable_car" | "gondola" | "mixed_lift" | "chair_lift")
        && !matches!(tag("access"), "private" | "no")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(tags: &[(&str, &str)], on_lift: bool) -> Option<&'static str> {
        kind(|key| tags.iter().find(|(k, _)| *k == key).map_or("", |&(_, v)| v), on_lift)
    }

    #[test]
    fn stations_are_told_apart_by_their_key() {
        assert_eq!(of(&[("railway", "station")], false), Some("train_station"));
        assert_eq!(of(&[("railway", "halt")], false), Some("train_station"));
        assert_eq!(of(&[("aerialway", "station")], true), Some("cable_car_station"));
        assert_eq!(of(&[("aerialway", "station")], false), Some("lift_station"));
        assert_eq!(of(&[("amenity", "bus_station")], false), None);
    }

    #[test]
    fn water_is_a_place_only_when_it_can_be_drunk() {
        assert_eq!(of(&[("amenity", "fountain"), ("drinking_water", "yes")], false), Some("fountain"));
        assert_eq!(of(&[("amenity", "fountain")], false), Some("decorative_fountain"));
        for (key, value) in [
            ("amenity", "drinking_water"),
            ("natural", "spring"),
            ("man_made", "water_tap"),
            ("amenity", "water_point"),
        ] {
            let source = (key, value);
            let dedicated = value == "drinking_water";
            assert_eq!(of(&[source], false), Some(if dedicated { value } else { "undrinkable_water" }));
            let yes = ("drinking_water", "yes");
            assert_eq!(of(&[source, yes], false), Some(value));
            for tags in [
                vec![source, ("drinking_water", "no")],
                vec![source, ("drinking_water", "conditional")],
                vec![source, yes, ("drinking_water:legal", "no")],
            ] {
                assert_eq!(of(&tags, false), Some("undrinkable_water"));
            }
        }
    }

    #[test]
    fn tags_that_change_the_kind() {
        assert_eq!(of(&[("tourism", "camp_site"), ("tents", "no")], false), Some("caravan_site"));
        assert_eq!(of(&[("amenity", "fuel")], false), Some("fuel"));
        assert_eq!(of(&[("amenity", "fuel"), ("shop", "no")], false), Some("fuel_no_shop"));
        assert_eq!(of(&[("amenity", "fuel"), ("automated", "yes")], false), Some("fuel_no_shop"));
        assert_eq!(of(&[("amenity", "shelter"), ("shelter_type", "basic_hut")], false), Some("hut"));
        assert_eq!(of(&[("amenity", "shelter"), ("shelter_type", "picnic_shelter")], false), Some("picnic_site"));
        assert_eq!(of(&[("amenity", "shelter"), ("shelter_type", "public_transport")], false), Some("other_shelter"));
        assert_eq!(of(&[("amenity", "shelter"), ("shelter_type", "lean_to")], false), Some("shelter"));
    }

    #[test]
    fn the_first_row_wins_whatever_the_order_of_the_tags() {
        assert_eq!(of(&[("amenity", "restaurant"), ("tourism", "alpine_hut")], false), Some("hut"));
        assert_eq!(of(&[("shop", "bakery"), ("amenity", "cafe")], false), Some("cafe"));
        assert_eq!(of(&[("tourism", "chalet")], false), None);
    }

    /// The place categories of the planner, its search and the iPhone app hold every kind of this rule, except the
    /// kinds of places that a rider cannot use, and no other kind.
    #[test]
    fn the_place_categories_hold_the_kinds_of_this_rule() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../../planner/search/place-kinds.json")).unwrap();
        let unusable = [
            "undrinkable_water",
            "decorative_fountain",
            "caravan_site",
            "fuel_no_shop",
            "lift_station",
            "other_shelter",
        ];
        let mut categorised: Vec<&str> = table["categories"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|category| category["kinds"].as_object().unwrap().keys().map(String::as_str))
            .collect();
        let mut given: Vec<&str> = KINDS
            .iter()
            .map(|&(_, _, kind)| kind)
            .chain(["hut", "picnic_site"])
            .filter(|kind| !unusable.contains(kind))
            .collect();
        for kinds in [&mut categorised, &mut given] {
            kinds.sort_unstable();
            kinds.dedup();
        }
        assert_eq!(categorised, given);
    }

    /// The device holds the categories of the planner, with the same names, kinds and labels in the same order.
    #[test]
    fn the_device_table_is_the_place_categories_of_the_planner() {
        use obc_formats::obcm::{PoiCategory, POI_SUBTYPES};
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../../../planner/search/place-kinds.json")).unwrap();
        let text = |value: &serde_json::Value| value.as_str().unwrap().to_string();
        let mut categories = Vec::new();
        let mut kinds = Vec::new();
        for category in table["categories"].as_object().unwrap().values() {
            categories.push(text(&category["plural"]));
            for (kind, label) in category["kinds"].as_object().unwrap() {
                kinds.push((text(&category["plural"]), kind.clone(), text(label)));
            }
        }
        assert_eq!(PoiCategory::ALL.map(PoiCategory::name).as_slice(), categories);
        let device: Vec<_> =
            POI_SUBTYPES.iter().map(|s| (s.category.name().into(), s.kind.into(), s.label.into())).collect();
        assert_eq!(device, kinds);
    }

    #[test]
    fn riders_take_cable_cars_gondolas_and_chairlifts() {
        let lift =
            |tags: &[(&str, &str)]| rider_lift(|key| tags.iter().find(|(k, _)| *k == key).map_or("", |&(_, v)| v));
        assert!(lift(&[("aerialway", "chair_lift")]));
        assert!(lift(&[("aerialway", "gondola")]));
        assert!(!lift(&[("aerialway", "t-bar")]));
        assert!(!lift(&[("aerialway", "goods")]));
        assert!(!lift(&[("aerialway", "cable_car"), ("access", "private")]));
    }
}
