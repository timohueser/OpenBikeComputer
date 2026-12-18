use crate::{geometry, model::Point, Error, Result};

/// The radii of the snap of a request point, each tried when the one before finds no road. The first
/// keeps the window of a dense city below the road limit of a snap. A later window can hold many
/// roads that the profile cannot use; the road limit bounds its work.
pub const RADII_M: [f64; 5] = [250.0, 1_000.0, 4_000.0, 16_000.0, 64_000.0];

/// The radius up to which a snap needs each cell that its window meets: an offline install holds
/// the cells within it of its areas.
pub const REACH_M: f64 = 1_000.0;

impl Default for Policy {
    fn default() -> Self {
        Self { radius_m: 250.0, ambiguity_m: 3.0, max_candidates: 8 }
    }
}

/// Refuses a policy that the snap does not allow.
pub(crate) fn check(policy: Policy) -> Result<()> {
    if !policy.ambiguity_m.is_finite()
        || !(0.0..=REACH_M).contains(&policy.ambiguity_m)
        || policy.max_candidates == 0
        || policy.max_candidates > 16
    {
        return Err(Error::InvalidRequest("Invalid snapping policy".into()));
    }
    Ok(())
}

/// The candidates among the attachments `found`, in any order: the nearest, those within
/// `policy.ambiguity_m` of it, and at most `policy.max_candidates`.
pub fn select(mut found: Vec<Candidate>, policy: Policy) -> Candidates {
    found.sort_by(|a, b| a.snap_distance_m.total_cmp(&b.snap_distance_m).then(a.position.road.cmp(&b.position.road)));
    if let Some(nearest) = found.first().map(|c| c.snap_distance_m) {
        found.retain(|c| c.snap_distance_m <= nearest + policy.ambiguity_m);
    }
    let truncated = found.len() > policy.max_candidates;
    found.truncate(policy.max_candidates);
    Candidates { truncated, retained: found }
}

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub road: u32,
    /// Fraction of the directed polyline's geometric length, from zero to one.
    pub fraction: f64,
}
impl Position {
    /// The opaque wire form. It keeps the exact fraction, so a pin matches only this position.
    pub fn id(&self) -> String {
        format!("{}:{}", self.road, self.fraction)
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub position: Position,
    pub projected: Point,
    pub snap_distance_m: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub radius_m: f64,
    pub ambiguity_m: f64,
    pub max_candidates: usize,
}

#[derive(Clone, Debug)]
pub struct Candidates {
    pub truncated: bool,
    pub retained: Vec<Candidate>,
}

/// The box (west, south, east, north) in microdegrees that holds each point within `radius` metres
/// of `point`.
pub fn window(point: Point, radius: f64) -> std::result::Result<[i32; 4], String> {
    if !radius.is_finite()
        || !(0.0..=RADII_M[RADII_M.len() - 1]).contains(&radius)
        || point.lat.unsigned_abs() > 85_000_000
        || point.lon.unsigned_abs() > 180_000_000
    {
        return Err(format!(
            "Snap windows require a radius up to {} km and latitude within ±85 degrees",
            RADII_M[RADII_M.len() - 1] / 1000.0
        ));
    }
    let lat = (radius / 0.110).ceil() as i32 + 2;
    let lon = (radius / (0.110 * (point.lat as f64 * 1e-6).to_radians().cos())).ceil() as i32 + 2;
    Ok([point.lon - lon, point.lat - lat, point.lon + lon, point.lat + lat])
}

/// The attachment of `point` to road `id` of shape `shape`, when the road is within `radius_m`.
pub fn project(id: u32, shape: &[Point], point: Point, radius_m: f64) -> Option<Candidate> {
    let mut nearest: Option<(usize, f64, f64)> = None;
    for (segment, pair) in shape.windows(2).enumerate() {
        let (t, distance) = geometry::project(point, pair[0], pair[1]);
        if nearest.is_none_or(|(.., best)| distance < best) {
            nearest = Some((segment, t, distance));
        }
    }
    let (segment, t, _) = nearest?;
    let (a, b) = (shape[segment], shape[segment + 1]);
    let projected = geometry::lerp(a, b, t);
    let snap_distance_m = point.distance(projected);
    if snap_distance_m > radius_m {
        return None;
    }
    let lengths = shape.windows(2).map(|p| p[0].distance(p[1]));
    let before: f64 = lengths.clone().take(segment).sum();
    let total: f64 = lengths.sum();
    if total <= 0.0 {
        return None;
    }
    let fraction = ((before + a.distance(b) * t) / total).clamp(0.0, 1.0);
    Some(Candidate { position: Position { road: id, fraction }, projected, snap_distance_m })
}
