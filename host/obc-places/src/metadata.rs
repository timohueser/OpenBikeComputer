//! OSM place extraction: classify nodes and closed ways by [`crate::subtype`], normalize names for
//! the device font, and collapse OSM double-mapping.
//!
//! This stage is deliberately config-free: the tag mapping is hardcoded, so packing the same extract
//! always yields the same POIs.

use std::collections::HashMap;

use obc_formats::obcm::{
    poi_category_of, settlement_class_of, PoiCategory, POI_NAME_LEN, SETTLEMENT_POPULATION_UNKNOWN, SUMMIT_SUBTYPE_ID,
};

/// The largest population the payload can hold: every value below the unknown one is real.
const SETTLEMENT_POPULATION_MAX: u16 = SETTLEMENT_POPULATION_UNKNOWN - 1;

use crate::hours::Schedule;

/// A classified POI candidate. Coordinates are µdeg (`round(deg * 1e6)`), the
/// same grid the serializer's chunk coords live on.
#[derive(Debug, Clone, PartialEq)]
pub struct Poi {
    pub metadata: obc_formats::obcm::PoiMetadata,
    /// Explicit topology and article links retained only at build time.
    pub access_nodes: Vec<i64>,
    pub wikidata: Option<String>,
    pub wikipedia: Option<String>,
    pub subtype: u8,
    pub lon_udeg: i32,
    pub lat_udeg: i32,
    /// At most 24 bytes: ASCII-folded place names, or UTF-8 summit and settlement names.
    pub name: Option<String>,
    /// Nodes mark entrances; way-centroids are derived. Drives dedup priority.
    pub from_node: bool,
    /// Parsed weekly schedule from the OSM `opening_hours` tag, or `None` when the POI has none
    /// that parses. The serializer pools these and stores a `hours_ref` on the record.
    pub hours: Option<Schedule>,
    /// Summit height in metres, from OSM `ele` or the shared DEM when the tag is absent.
    pub elevation_m: Option<i16>,
    /// Settlement population in whole people, when the source gives a usable value.
    pub population: Option<u32>,
}

/// Explicit source links for offline landmark preparation, including entities with no place category.
#[derive(Debug, Clone, PartialEq)]
pub struct LandmarkLink {
    pub metadata: obc_formats::obcm::PoiMetadata,
    pub wikidata: Option<String>,
    pub wikipedia: Option<String>,
    pub hours: Option<Schedule>,
}

impl From<&Poi> for LandmarkLink {
    fn from(poi: &Poi) -> Self {
        Self {
            metadata: poi.metadata,
            wikidata: poi.wikidata.clone(),
            wikipedia: poi.wikipedia.clone(),
            hours: poi.hours.clone(),
        }
    }
}

/// Build-only subtype zero carries an explicit Wiki link through source topology resolution.
pub fn classify_linked<'a>(tags: impl IntoIterator<Item = (&'a str, &'a str)> + Clone) -> Option<Classification<'a>> {
    classify(tags.clone()).or_else(|| {
        let tags: Vec<_> = tags.into_iter().collect();
        tags.iter().any(|(key, _)| matches!(*key, "wikidata" | "wikipedia")).then(|| Classification {
            subtype: 0,
            name: tags.iter().find(|(key, _)| *key == "name").and_then(|(_, value)| normalize_name(value)),
            raw_hours: tags.iter().find(|(key, _)| *key == "opening_hours").map(|(_, value)| *value),
            elevation_m: None,
            population: None,
        })
    })
}

/// Classified OSM point metadata before schedule parsing and DEM height lookup.
#[derive(Debug, PartialEq)]
pub struct Classification<'a> {
    pub subtype: u8,
    pub name: Option<String>,
    pub raw_hours: Option<&'a str>,
    pub elevation_m: Option<i16>,
    pub population: Option<u32>,
}

/// Classify by [`crate::subtype`], then normalize device names and metadata. An aerialway station
/// passes here as if a rider lift reached it: only the ingest, which reads the lift lines, can tell
/// ([`crate::osm::Lifts`]). The no-match path allocates nothing.
pub fn classify<'a, I>(tags: I) -> Option<Classification<'a>>
where
    I: IntoIterator<Item = (&'a str, &'a str)> + Clone,
{
    let tag = |key: &str| tags.clone().into_iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v);
    let subtype = crate::subtype(tag, true)?;
    let mut raw_name: Option<&str> = None;
    let mut short_name: Option<&str> = None;
    let mut name_en: Option<&str> = None;
    let mut int_name: Option<&str> = None;
    let mut raw_hours: Option<&str> = None;
    let mut elevation_m = None;
    let mut population = None;
    for (k, v) in tags {
        if k == "name" {
            raw_name = Some(v);
            continue;
        }
        if k == "short_name" {
            short_name = Some(v);
            continue;
        }
        if k == "name:en" {
            name_en = Some(v);
            continue;
        }
        if k == "int_name" {
            int_name = Some(v);
            continue;
        }
        if k == "population" {
            // Free text in OSM: keep it only when the whole value is a number once the spaces are
            // removed. A separator or a qualifier, such as `12,000` or `~500`, gives unknown.
            population = v.split_whitespace().collect::<String>().parse::<u32>().ok();
            continue;
        }
        if k == "opening_hours" {
            raw_hours = Some(v);
            continue;
        }
        if k == "ele" {
            let value = v.trim().strip_suffix('m').unwrap_or(v).trim().parse::<f64>().ok();
            elevation_m =
                value.filter(|v| v.is_finite() && (-32767.0..=32767.0).contains(&v.round())).map(|v| v.round() as i16);
            continue;
        }
    }
    let fallbacks = || [name_en, int_name].into_iter().flatten();
    if subtype == SUMMIT_SUBTYPE_ID {
        let name = utf8_record_name(&crate::name::device_name(raw_name?, fallbacks())?)?;
        return Some(Classification { subtype, name: Some(name), raw_hours: None, elevation_m, population: None });
    }
    if settlement_class_of(subtype).is_some() {
        let name = utf8_record_name(&pick_settlement_name(raw_name?, short_name, fallbacks())?)?;
        return Some(Classification { subtype, name: Some(name), raw_hours: None, elevation_m: None, population });
    }
    Some(Classification {
        subtype,
        name: raw_name.and_then(normalize_name),
        raw_hours,
        elevation_m: None,
        population: None,
    })
}

/// The record payload of a settlement: the population in hundreds of people, saturating, or
/// [`SETTLEMENT_POPULATION_UNKNOWN`] when the source gave no usable value. The clamp happens before
/// the cast, so a nonsense tag lands on the maximum instead of wrapping.
pub fn settlement_payload(population: Option<u32>) -> u16 {
    population.map_or(SETTLEMENT_POPULATION_UNKNOWN, |n| (n / 100).min(SETTLEMENT_POPULATION_MAX as u32) as u16)
}

/// Cut a UTF-8 name to the record's fixed `Name` field on a character boundary. Summits and
/// settlements keep their own spelling inside the device glyph repertoire, so this is the whole
/// treatment they get after [`crate::name::device_name`]. `None` when the name is empty or holds a
/// control character.
fn utf8_record_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    let mut end = name.len().min(POI_NAME_LEN);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let name = &name[..end];
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.into())
}

/// Choose the settlement name the device can draw, through the shared fall-back ladder.
///
/// The local name is `short_name` when the source gives a shorter one — the map shows 12
/// characters, so "Freiburg" is the whole label where "Freiburg im Breisgau" is a cut.
fn pick_settlement_name<'a>(
    name: &str,
    short_name: Option<&str>,
    fallbacks: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let local = short_name
        .map(str::trim)
        .filter(|short| !short.is_empty() && short.chars().count() < name.trim().chars().count())
        .unwrap_or(name);
    crate::name::device_name(local, fallbacks)
}

/// Fill missing summit heights from the shared geographic terrain lattice.
pub fn fill_summit_elevations(pois: &mut [Poi], terrain: &mut dyn obc_elevation::ElevationSource) {
    for poi in pois {
        if poi.subtype == SUMMIT_SUBTYPE_ID && poi.elevation_m.is_none() {
            poi.elevation_m = terrain.sample(poi.lat_udeg, poi.lon_udeg);
        }
    }
}

/// Normalize an OSM `name` for the record's fixed-width, printable-ASCII `Name` field, one byte per
/// char: spell every character in ASCII, replace anything unreachable with a word break, collapse
/// whitespace, trim, and cap at 24 bytes. Empty after all that gives `None`, and the device shows
/// the subtype label.
///
/// The fold is a format constraint, not a font one: the device font renders Latin-1 and Latin
/// Extended-A for phone-supplied route and ride names, and only these fixed-width packed POI names
/// fold.
pub fn normalize_name(raw: &str) -> Option<String> {
    let mut out = crate::name::to_ascii_name(raw);
    // Byte cap: everything is ASCII by now, so bytes == chars; re-trim in case
    // the cut lands just after a space.
    out.truncate(24);
    while out.ends_with(' ') {
        out.pop();
    }
    (!out.is_empty()).then_some(out)
}

pub fn dedupe(candidates: Vec<Poi>) -> (Vec<Poi>, usize) {
    let mut seen = std::collections::HashSet::new();
    let total = candidates.len();
    let kept: Vec<_> =
        candidates.into_iter().filter(|p| p.metadata.source.0 == 0 || seen.insert(p.metadata.source)).collect();
    let dropped = total - kept.len();
    (kept, dropped)
}

/// Resolve only explicit OSM node membership, never nearby geometry.
pub fn resolve_approaches(
    pois: &mut [Poi],
    ways: &[crate::routing::RoutableWay],
    profiles: &[obc_map_core::serialize::NavProfile],
) {
    let wanted: std::collections::HashSet<_> = pois.iter().flat_map(|p| p.access_nodes.iter().copied()).collect();
    let mut nodes: HashMap<i64, ((i32, i32), u8)> = HashMap::new();
    for way in ways {
        let mask = profiles.iter().enumerate().fold(0, |mask, (i, profile)| {
            if profile.highway[(way.kind & 31) as usize] != 0 && profile.surface[(way.kind >> 5) as usize] != 0 {
                mask | (1 << i)
            } else {
                mask
            }
        });
        for (&id, &coord) in way.node_ids.iter().zip(&way.coords) {
            if wanted.contains(&id) {
                nodes.entry(id).and_modify(|v| v.1 |= mask).or_insert((coord, mask));
            }
        }
    }
    for poi in pois {
        poi.metadata.approach = poi
            .access_nodes
            .iter()
            .filter_map(|id| {
                let &(coord, mask) = nodes.get(id)?;
                (mask != 0).then_some((*id, coord, mask))
            })
            .min_by_key(|(id, _, _)| *id)
            .map(|(id, (lon, lat), profile_mask)| obc_formats::obcm::PoiApproach {
                source: obc_formats::obcm::SourceId::osm(1, id as u64),
                lat,
                lon,
                profile_mask,
            });
    }
}

/// The pack-log line: the count of each category and of the settlements, and how many dedup dropped.
pub fn format_counts(pois: &[Poi], dropped: usize) -> String {
    let count = |category| pois.iter().filter(|p| poi_category_of(p.subtype) == category).count();
    let places: Vec<String> =
        PoiCategory::ALL.iter().map(|&c| format!("{} {}", c.name().to_lowercase(), count(Some(c)))).collect();
    format!("pois: {}, settlements {} (dedup dropped {dropped})", places.join(", "), count(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ring_centroid, to_udeg};
    use obc_formats::obcm::{poi_label_of, subtype_of_kind, SETTLEMENT_SUBTYPE_TOWN};

    #[test]
    fn a_rock_without_a_name_is_no_place_and_a_marked_pass_is() {
        let subtype = |tags: &[(&'static str, &'static str)]| classify(tags.iter().copied()).map(|c| c.subtype);
        assert_eq!(subtype(&[("natural", "peak"), ("name", "  ")]), None);
        assert_eq!(subtype(&[("natural", "saddle")]), None);
        assert_eq!(subtype(&[("natural", "saddle"), ("name", "Joch")]), Some(subtype_of_kind("pass")));
        assert_eq!(subtype(&[("natural", "saddle"), ("mountain_pass", "yes")]), Some(subtype_of_kind("pass")));
        assert_eq!(
            subtype(&[("natural", "saddle"), ("tourism", "alpine_hut")]),
            Some(subtype_of_kind("hut")),
            "only the pass needs the name"
        );
    }

    #[test]
    fn summit_names_heights_and_close_twins_are_preserved() {
        let Classification { subtype, name, raw_hours: hours, elevation_m: height, .. } =
            classify([("natural", "peak"), ("name", "Mönch"), ("ele", "4107.4 m"), ("opening_hours", "24/7")]).unwrap();
        assert_eq!((subtype, name.as_deref(), hours, height), (SUMMIT_SUBTYPE_ID, Some("Mönch"), None, Some(4107)));
        assert!(classify([("natural", "peak")]).is_none());
        let tags = |height| classify([("natural", "peak"), ("name", "Hill"), ("ele", height)]).unwrap().elevation_m;
        assert_eq!(tags("-25.7"), Some(-26));
        for value in ["NaN", "32768", "-32768", "unknown"] {
            assert_eq!(tags(value), None);
        }
        let name = classify([("natural", "peak"), ("name", "abcdefghijklmnopqrstuvwé")]).unwrap().name.unwrap();
        assert_eq!(name, "abcdefghijklmnopqrstuvw", "UTF-8 truncation keeps whole characters");
        let a = poi(SUMMIT_SUBTYPE_ID, 48.0, 7.8, Some("West summit"), true);
        let b = poi(SUMMIT_SUBTYPE_ID, 48.0001, 7.8, Some("East summit"), true);
        let (mut summits, dropped) = dedupe(vec![a.clone(), a, b]);
        assert_eq!((summits.len(), dropped), (2, 1), "distinct nearby summits are not merged");
        summits[0].elevation_m = Some(100);
        struct Terrain;
        impl obc_elevation::ElevationSource for Terrain {
            fn sample(&mut self, _: i32, _: i32) -> Option<i16> {
                Some(-20)
            }
        }
        fill_summit_elevations(&mut summits, &mut Terrain);
        assert_eq!(summits[0].elevation_m, Some(100), "OSM elevation wins");
        assert_eq!(summits[1].elevation_m, Some(-20), "missing elevation uses the DEM");
    }

    #[test]
    fn classify_no_match_and_name_capture() {
        assert_eq!(classify([("amenity", "parking"), ("name", "P1")]), None);
        assert_eq!(classify([("shop", "florist")]), None);
        let Classification { subtype: sub, name, raw_hours: hours, .. } =
            classify([("name", "Alte Quelle"), ("natural", "spring"), ("drinking_water", "yes")]).unwrap();
        assert_eq!((sub, name.as_deref(), hours), (subtype_of_kind("spring"), Some("Alte Quelle"), None));
        // opening_hours captured raw alongside the match (parsed by the caller).
        let Classification { subtype: sub, raw_hours: hours, .. } =
            classify([("shop", "supermarket"), ("opening_hours", "Mo-Fr 08:00-18:00")]).unwrap();
        assert_eq!((sub, hours), (subtype_of_kind("supermarket"), Some("Mo-Fr 08:00-18:00")));
        // Key and value must both match — near misses don't classify.
        assert_eq!(classify([("natural", "water")]), None);
        assert_eq!(classify([("building", "supermarket")]), None);
    }

    #[test]
    fn centroid_square_and_degenerate() {
        // Unit square with closing vertex — centroid dead center.
        let sq = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0), (0.0, 0.0)];
        assert_eq!(ring_centroid(&sq), (1.0, 1.0));
        // Winding order must not matter.
        let sq_cw = [(0.0, 0.0), (0.0, 2.0), (2.0, 2.0), (2.0, 0.0), (0.0, 0.0)];
        assert_eq!(ring_centroid(&sq_cw), (1.0, 1.0));
        // Degenerate: a collinear ring has zero area, so the vertex mean, with the closing vertex
        // excluded so the mean is not biased toward it.
        let line = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.0, 0.0)];
        let (cx, cy) = ring_centroid(&line);
        assert!((cx - 1.0).abs() < 1e-12 && cy == 0.0);
        // Two distinct vertices ⇒ mean of the two.
        let seg = [(0.0, 0.0), (4.0, 2.0), (0.0, 0.0)];
        assert_eq!(ring_centroid(&seg), (2.0, 1.0));
    }

    #[test]
    fn name_fold_umlauts_and_diacritics() {
        assert_eq!(normalize_name("Müller Bäckerei").as_deref(), Some("Mueller Baeckerei"));
        assert_eq!(normalize_name("Weißes Rößl").as_deref(), Some("Weisses Roessl"));
        assert_eq!(normalize_name("Café à l'Ouest").as_deref(), Some("Cafe a l'Ouest"));
        assert_eq!(normalize_name("Żabka Šumava").as_deref(), Some("Zabka Sumava"));
        assert_eq!(normalize_name("Señor Løkke").as_deref(), Some("Senor Lokke"));
    }

    #[test]
    fn name_unmappable_becomes_empty_or_break() {
        // Pure CJK ⇒ unnamed (device falls back to the subtype label).
        assert_eq!(normalize_name("北京烤鸭"), None);
        // Greek and Cyrillic transliterate rather than vanish.
        assert_eq!(normalize_name("Καφενείο").as_deref(), Some("Kafeneio"));
        // Mixed: the unmappable run breaks the word instead of gluing neighbors.
        assert_eq!(normalize_name("Edeka 市場 Nord").as_deref(), Some("Edeka Nord"));
        assert_eq!(normalize_name("AB水CD").as_deref(), Some("AB CD"));
        // Whitespace collapse + trim, control chars stripped.
        assert_eq!(normalize_name("  Zum  \t Hirschen ").as_deref(), Some("Zum Hirschen"));
        assert_eq!(normalize_name("\u{7f}\u{1}"), None);
    }

    #[test]
    fn name_truncates_at_24_bytes() {
        let exact = "123456789012345678901234"; // 24 bytes (the v7 Name field width)
        assert_eq!(normalize_name(exact).as_deref(), Some(exact));
        assert_eq!(normalize_name("1234567890123456789012345").as_deref(), Some(exact));
        // A cut landing right after a space must not leave a trailing space.
        assert_eq!(normalize_name("12345678901234567890123 X").as_deref(), Some("12345678901234567890123"));
        // Fold digraphs count toward the cap (bytes, not source chars): 12 × "ae" = 24 bytes.
        assert_eq!(normalize_name("ääääääääääää").as_deref(), Some("aeaeaeaeaeaeaeaeaeaeaeae"));
    }

    fn poi(subtype: u8, lat: f64, lon: f64, name: Option<&str>, from_node: bool) -> Poi {
        Poi {
            metadata: obc_formats::obcm::PoiMetadata {
                source: obc_formats::obcm::SourceId::osm(
                    1,
                    ((to_udeg(lat) as u32 as u64) << 20 | to_udeg(lon) as u32 as u64).max(1),
                ),
                approach: None,
            },
            access_nodes: Vec::new(),
            wikidata: None,
            wikipedia: None,
            subtype,
            lon_udeg: to_udeg(lon),
            lat_udeg: to_udeg(lat),
            name: name.map(String::from),
            from_node,
            hours: None,
            elevation_m: None,
            population: None,
        }
    }

    #[test]
    fn distinct_colocated_entities_survive() {
        use obc_formats::obcm::SourceId;
        let mut a = poi(1, 48.0, 7.8, Some("A"), true);
        let mut b = a.clone();
        a.metadata.source = SourceId::osm(1, 100);
        b.metadata.source = SourceId::osm(1, 101);
        let (kept, dropped) = dedupe(vec![a.clone(), b, a]);
        assert_eq!(kept.len(), 2);
        assert_eq!(dropped, 1);
    }

    #[test]
    fn approach_requires_explicit_topology() {
        use crate::routing::RoutableWay;
        let mut linked = poi(1, 48.0, 7.8, Some("A"), true);
        linked.access_nodes = vec![10];
        let mut unrelated = linked.clone();
        unrelated.access_nodes = vec![11];
        let mut pois = vec![linked, unrelated];
        let ways = [RoutableWay {
            node_ids: vec![10, 20],
            coords: vec![(7_800_000, 48_000_000), (7_800_010, 48_000_000)],
            kind: 1,
            no_ride: 0,
        }];
        resolve_approaches(&mut pois, &ways, &obc_map_core::config::default_profiles());
        assert!(pois[0].metadata.approach.is_some());
        assert!(pois[1].metadata.approach.is_none());
    }

    #[test]
    fn counts_line_format() {
        let of = |kind| poi(subtype_of_kind(kind), 48.0, 7.8, None, true);
        let pois = [of("spring"), of("fountain"), of("campsite"), poi(SETTLEMENT_SUBTYPE_TOWN, 48.0, 7.8, None, true)];
        let line = format_counts(&pois, 3);
        assert!(line.starts_with("pois: water 2, groceries 0, cafés & restaurants 0, campsites 1, "), "{line}");
        assert!(line.ends_with(", viewpoints 0, settlements 1 (dedup dropped 3)"), "{line}");
    }

    /// One settlement tag set: the `place` value plus whatever else the case needs.
    fn place<'a>(value: &'a str, tags: &[(&'a str, &'a str)]) -> Option<Classification<'a>> {
        let mut all = vec![("place", value)];
        all.extend_from_slice(tags);
        classify(all)
    }

    #[test]
    fn place_tags_classify_to_settlement_subtypes() {
        for (value, label) in [("city", "City"), ("town", "Town"), ("village", "Village"), ("hamlet", "Hamlet")] {
            let c = place(value, &[("name", "Ort")]).expect("a named place classifies");
            assert_eq!((poi_label_of(c.subtype), c.name.as_deref()), (Some(label), Some("Ort")));
        }
        assert_eq!(place("suburb", &[("name", "Ort")]), None, "only the four captured classes");
    }

    #[test]
    fn a_place_kind_wins_over_a_settlement_tag() {
        let c = place("village", &[("shop", "bakery"), ("name", "Baeckerdorf")]).expect("classifies");
        assert_eq!(c.subtype, subtype_of_kind("bakery"));
    }

    #[test]
    fn a_settlement_keeps_its_diacritics() {
        let c = place("village", &[("name", "Grüßau")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("Grüßau"), "the device font holds these, so nothing folds");
    }

    #[test]
    fn an_unshowable_name_folds_then_falls_back_to_english() {
        let c = place("village", &[("name", "Мирный")]).expect("Cyrillic transliterates");
        assert_eq!(c.name.as_deref(), Some("Mirnyy"), "no fall-back is needed once the fold reaches it");
        let c = place("village", &[("name", "東京"), ("name:en", "Tokyo")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("Tokyo"));
        let c = place("village", &[("name", "東京"), ("int_name", "Tokyo")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("Tokyo"), "int_name is the last fall-back");
        // A name the fold can spell never reaches the language fall-backs.
        let c = place("village", &[("name", "Ost—Dorf"), ("name:en", "East")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("Ost-Dorf"), "the fold answers first");
    }

    #[test]
    fn a_shorter_short_name_wins() {
        let c = place("city", &[("name", "Freiburg im Breisgau"), ("short_name", "Freiburg")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("Freiburg"), "the map shows 12 characters");
        // A short name that is not shorter, empty, or absent leaves the name alone.
        for short in ["Freiburg im Breisgau i. Br.", "  ", "Freiburg im Breisgau"] {
            let c = place("city", &[("name", "Freiburg im Breisgau"), ("short_name", short)]).expect("classifies");
            assert_eq!(c.name.as_deref(), Some("Freiburg im Breisgau"));
        }
        // The choice happens first; the fall-backs and the byte cut run on its result.
        let c = place("village", &[("name", "東京都"), ("short_name", "東京"), ("name:en", "Tokyo")]).expect("class");
        assert_eq!(c.name.as_deref(), Some("Tokyo"));
    }

    #[test]
    fn a_settlement_without_a_name_is_dropped() {
        assert_eq!(place("village", &[]), None);
        assert_eq!(place("village", &[("name", "  ")]), None);
    }

    #[test]
    fn a_long_settlement_name_is_cut_on_a_character_boundary() {
        let c = place("hamlet", &[("name", "A very long settlement name indeed")]).expect("classifies");
        let name = c.name.expect("named");
        assert_eq!((name.as_str(), name.len()), ("A very long settlement n", POI_NAME_LEN));
        let c = place("hamlet", &[("name", "abcdefghijklmnopqrstuvwé")]).expect("classifies");
        assert_eq!(c.name.as_deref(), Some("abcdefghijklmnopqrstuvw"), "a two-byte character does not split");
    }

    #[test]
    fn a_population_becomes_hundreds_and_saturates() {
        let payload = |tags: &[(&str, &str)]| settlement_payload(place("city", tags).expect("classifies").population);
        assert_eq!(payload(&[("name", "Testville"), ("population", "250000")]), 2500);
        assert_eq!(payload(&[("name", "Testville"), ("population", "900000000")]), SETTLEMENT_POPULATION_MAX);
        assert_eq!(payload(&[("name", "Testville")]), SETTLEMENT_POPULATION_UNKNOWN);
        assert_eq!(payload(&[("name", "Testville"), ("population", "about 900")]), SETTLEMENT_POPULATION_UNKNOWN);
        assert_eq!(payload(&[("name", "Testville"), ("population", "12 500")]), 125, "spaces are removed");
    }
}
