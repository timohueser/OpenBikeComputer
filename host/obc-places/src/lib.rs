//! OSM place classification and coordinates shared by host builders.

pub mod hours;
pub mod kind;
pub mod links;
pub mod metadata;
pub mod name;
pub mod osm;
pub mod routing;

use obc_formats::obcm::{
    poi_subtype_id, SETTLEMENT_SUBTYPE_CITY, SETTLEMENT_SUBTYPE_HAMLET, SETTLEMENT_SUBTYPE_TOWN,
    SETTLEMENT_SUBTYPE_VILLAGE,
};

/// The record subtype of the object whose tag values `tag` gives (empty when it lacks the tag): its
/// [`kind::kind`], else its settlement class. An object can carry both, and the place is the one the
/// rider looks for. `None` for an object that is neither, and for one that needs a name and has none.
pub fn subtype<'a>(tag: impl Fn(&str) -> &'a str, on_lift: bool) -> Option<u8> {
    let named = !tag("name").trim().is_empty();
    if let Some((kind, subtype)) = kind::kind(&tag, on_lift).and_then(|kind| Some((kind, poi_subtype_id(kind)?))) {
        let needs_name = kind == "summit" || (kind == "pass" && tag("mountain_pass") != "yes");
        return (named || !needs_name).then_some(subtype);
    }
    let class = match tag("place") {
        "city" => SETTLEMENT_SUBTYPE_CITY,
        "town" => SETTLEMENT_SUBTYPE_TOWN,
        "village" => SETTLEMENT_SUBTYPE_VILLAGE,
        "hamlet" => SETTLEMENT_SUBTYPE_HAMLET,
        _ => return None,
    };
    named.then_some(class)
}

/// Convert exact-osmium degrees to the µdeg grid.
pub fn to_udeg(deg: f64) -> i32 {
    (deg * 1e6).round() as i32
}

/// Ring centroid of a closed way (standard shoelace-weighted formula) in
/// degrees. `coords` carries the duplicated closing vertex. Degenerate rings
/// (zero/near-zero area, or fewer than 3 distinct vertices) fall back to the
/// vertex mean over the distinct vertices.
pub fn ring_centroid(coords: &[(f64, f64)]) -> (f64, f64) {
    // Distinct vertices: drop the duplicated closing point.
    let pts = if coords.len() >= 2 && coords.first() == coords.last() { &coords[..coords.len() - 1] } else { coords };
    if pts.len() >= 3 {
        // Shoelace in coordinates local to the first vertex — raw lon/lat
        // products (~400) vs building-sized areas (~1e-7 deg²) would eat the
        // centroid's precision through cancellation (µdeg-level error).
        let (rx, ry) = pts[0];
        let (mut a2, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for i in 0..pts.len() {
            let (x0, y0) = (pts[i].0 - rx, pts[i].1 - ry);
            let j = (i + 1) % pts.len();
            let (x1, y1) = (pts[j].0 - rx, pts[j].1 - ry);
            let cross = x0 * y1 - x1 * y0;
            a2 += cross;
            cx += (x0 + x1) * cross;
            cy += (y0 + y1) * cross;
        }
        // ~1e-12 deg² ≈ a few cm² — below that the shoelace division is noise.
        if a2.abs() > 1e-12 {
            return (rx + cx / (3.0 * a2), ry + cy / (3.0 * a2));
        }
    }
    let n = pts.len().max(1) as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |(sx, sy), &(x, y)| (sx + x, sy + y));
    (sx / n, sy / n)
}

/// Use the largest outer ring, with a coordinate tie-break independent of member order.
pub fn area_center<'a>(outers: impl IntoIterator<Item = &'a [(f64, f64)]>) -> Option<(f64, f64)> {
    outers
        .into_iter()
        .filter(|ring| !ring.is_empty())
        .map(|ring| {
            let (x, y) = ring[0];
            let area =
                ring.windows(2).map(|p| (p[0].0 - x) * (p[1].1 - y) - (p[1].0 - x) * (p[0].1 - y)).sum::<f64>().abs();
            (area, ring_centroid(ring))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1 .0.total_cmp(&b.1 .0)).then(a.1 .1.total_cmp(&b.1 .1)))
        .map(|(_, point)| point)
}
