//! The checks of the placed parts (Tunnel parts in the spec, Checks), on the ground that the device builds there: the
//! wall that the ground over a head's frame line needs (`Numbers::capped`), the ground in front of an opening and over
//! a tube past its part. They are counted with places; none takes a kind.

use serde_json::{json, Value};

use super::floor::Floor;
use super::ladder::Kind;
use super::measure::Site;
use super::{Curve, Opening};

/// The metres in front of a head wall's front face of the rows that the clear check reads.
pub(crate) const FRONT_M: [f64; 3] = [0.05, 0.5, 1.0];

/// The most that the ground in front of an opening may lie over its floor and its way's rise: over a kerb and a
/// forecourt's camber, under a block that hides an opening.
pub(crate) const CLEAR_M: f64 = 0.5;

/// The most that the ground in front of a hole's head lies over the hole's floor, less the rise of its way out from the
/// opening: on each front row, on the hole's axis (`x` metres to the left on the row). `rise` is the metres per metre
/// that its floor falls in from the opening; `frame` the metres from the frame line to the head wall's front face.
pub(crate) fn blocked(site: &Site, right: u32, x: f64, (floor, rise, frame): (f64, f64, f64)) -> f64 {
    let rows = FRONT_M.iter().enumerate();
    let over = rows.filter_map(|(r, d)| Some(site.in_front(right, r, x)? - rise.max(0.0) * (frame + d)));
    over.fold(f64::NEG_INFINITY, f64::max) - floor
}

/// Where a tube shows out of the ground past its part: the first metre in from opening `o`, from `reach` to the middle
/// of its room, where the ground over its centre line (`site`'s stations, `moved` metres behind the opening) lies under
/// its crown and shell; the point there and the metres under. A box runs to the other end's part.
pub(crate) fn exposed(
    (o, curve): (&Opening, &Curve),
    (site, moved): (&Site, f64),
    (floor, reach, shell): (&Floor, f64, f64),
) -> Option<([f64; 2], f64)> {
    let sign = if o.end == 0 { 1.0 } else { -1.0 };
    (site.stations.iter().enumerate()).find_map(|(j, st)| {
        let m = j as f64 - moved;
        if m < reach || m > curve.len / 2.0 {
            return None;
        }
        let s = o.s + sign * m;
        let (f, h) = floor.at(s);
        let under = f + h + shell - st[0]?;
        (under > 0.01).then(|| (curve.at(s).0.p, under))
    })
}

/// The counts of the checks: the heads whose wall the ground needs over the limit, the holes whose opening is not clear
/// and the tubes out of the ground past their parts, each with ten places (of the last two the worst).
pub(crate) fn metrics(walls: &[[f64; 2]], blocked: &[(f64, [f64; 2], &str)], out: &[(f64, [f64; 2], &str)]) -> Value {
    let place = |p: [f64; 2]| {
        let [lat, lon] = crate::degrees(p);
        format!("{lat:.5},{lon:.5}")
    };
    let worst = |list: &[(f64, [f64; 2], &str)]| {
        let mut list = list.to_vec();
        list.sort_by(|x, y| y.0.total_cmp(&x.0));
        let shown = list.iter().take(10).map(|(m, p, class)| format!("{} {class} {m:.2} m", place(*p)));
        shown.collect::<Vec<_>>().join("; ")
    };
    json!({
        "walls_over_the_limit": walls.len(),
        "walls_over_the_limit_places": walls.iter().take(10).map(|&p| place(p)).collect::<Vec<_>>().join("; "),
        "openings_not_clear": blocked.len(),
        "openings_not_clear_places": worst(blocked),
        "tubes_out_of_the_ground": out.len(),
        "tubes_out_of_the_ground_places": worst(out),
    })
}

/// Whether a hole of this kind and collar opens: a free end with no collar is closed.
pub(crate) fn opens(kind: Kind, collar: f64) -> bool {
    kind != Kind::Free || collar >= 0.005
}
