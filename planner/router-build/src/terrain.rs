use obc_dem::planner::{Recent, Terrain};
use planner_router::model::{self, Point, NO_ELEVATION};

/// The side of a fine cell, in microdegrees: the terrain visits the roads by cell, so that it keeps
/// few squares decoded.
const CELL: i32 = 10_000;

/// The fine cell (latitude, longitude) of `point`.
pub(crate) fn cell(point: Point) -> (i32, i32) {
    (point.lat.div_euclid(CELL), point.lon.div_euclid(CELL))
}

/// The ground height at a point, or `None` where it is unknown.
pub type Height<'a> = Box<dyn FnMut(Point) -> Result<Option<f64>, String> + 'a>;

/// Makes a `Height` for each task of the sampling, which runs on all cores.
pub type Heights<'f, 'a> = &'f (dyn Fn() -> Height<'a> + Sync);

/// The heights of `terrain`. The `Height` of a task keeps the tiles that it read last.
pub fn heights<'a>(terrain: &'a Terrain) -> impl Fn() -> Height<'a> + Sync {
    move || {
        let mut recent = Recent::default();
        Box::new(move |point: Point| terrain.height(point.lat, point.lon, &mut recent))
    }
}

/// The warning of a package with terrain.
pub const WARNING: &str = "Terrain estimates use samples at most 20 m apart and a 20 m filter radius. Bridge and tunnel heights interpolate their endpoints.";

/// Resamples one road `shape` to points at most 20 m apart and writes them with their heights into
/// `out`, which has `resampled_len(shape)` points. A height is a whole number of decimetres. A
/// missing sample stays unknown. Returns the
/// ascent and the descent in metres. It samples the smaller of `shape` and its reverse, by
/// (latitude, longitude): the reverse of a shape gets the same points in reverse order and the
/// ascent and descent swapped, also where the rounding of the interpolation depends on its
/// direction.
pub fn sample(
    shape: &[Point],
    structure: bool,
    height: impl FnMut(Point) -> Result<Option<f64>, String>,
    out: &mut [Point],
) -> Result<(u32, u32), String> {
    let position = |p: &Point| (p.lat, p.lon);
    if !shape.iter().rev().map(position).lt(shape.iter().map(position)) {
        return sample_along(shape, structure, height, out);
    }
    let reverse: Vec<Point> = shape.iter().rev().copied().collect();
    let (ascent, descent) = sample_along(&reverse, structure, height, out)?;
    out.reverse();
    Ok((descent, ascent))
}

/// `sample` in the direction of `shape`.
fn sample_along(
    shape: &[Point],
    structure: bool,
    mut height: impl FnMut(Point) -> Result<Option<f64>, String>,
    out: &mut [Point],
) -> Result<(u32, u32), String> {
    if shape.len() < 2 {
        return Err("Terrain requires a road with at least two points".into());
    }
    let mut next = 0;
    for pair in shape.windows(2) {
        let pieces = pieces(pair[0], pair[1]);
        for i in 0..pieces {
            let t = i as f64 / pieces as f64;
            out[next] = Point {
                lat: (pair[0].lat as f64 + (pair[1].lat as f64 - pair[0].lat as f64) * t).round() as i32,
                lon: (pair[0].lon as f64 + (pair[1].lon as f64 - pair[0].lon as f64) * t).round() as i32,
                elevation: NO_ELEVATION,
            };
            next += 1;
        }
    }
    out[next] = shape[shape.len() - 1];
    let dense = &mut out[..=next];
    if structure {
        let valid = |h: f64| h.is_finite() && (-500.0..=9000.0).contains(&h);
        let start = height(dense[0])?.filter(|h| valid(*h));
        let end = height(dense[next])?.filter(|h| valid(*h));
        let total: f64 = dense.windows(2).map(|p| p[0].distance(p[1])).sum();
        let mut distance = 0.0;
        for i in 0..dense.len() {
            if i > 0 {
                distance += dense[i - 1].distance(dense[i]);
            }
            dense[i].elevation = match (start, end) {
                (Some(a), Some(b)) => (a + (b - a) * distance / total.max(0.01)) as f32,
                _ => NO_ELEVATION,
            };
        }
    } else {
        for point in dense.iter_mut() {
            point.elevation = height(*point)?
                .filter(|h| h.is_finite() && (-500.0..=9000.0).contains(h))
                .map(|h| h as f32)
                .unwrap_or(NO_ELEVATION);
        }
        // Symmetric distance-window filtering gives the same heights in either direction.
        let raw = dense.to_vec();
        for (i, point) in dense.iter_mut().enumerate() {
            if i == 0 || i + 1 == raw.len() || raw[i].elevation == NO_ELEVATION {
                continue;
            }
            let mut sum = raw[i].elevation as f64;
            let mut count = 1;
            for direction in [-1isize, 1] {
                let mut index = i as isize + direction;
                let mut distance = 0.0;
                while index >= 0 && (index as usize) < raw.len() {
                    let current = raw[index as usize];
                    distance += current.distance(raw[(index - direction) as usize]);
                    if distance > 20.0 || current.elevation == NO_ELEVATION {
                        break;
                    }
                    sum += current.elevation as f64;
                    count += 1;
                    index += direction;
                }
            }
            point.elevation = (sum / count as f64) as f32;
        }
    }
    for point in dense.iter_mut().filter(|point| point.elevation != NO_ELEVATION) {
        point.elevation = model::height(model::decimetres(point.elevation.into()));
    }
    let mut ascent = 0.0f64;
    let mut descent = 0.0f64;
    for pair in dense.windows(2) {
        if pair.iter().all(|p| p.elevation != NO_ELEVATION) {
            let delta = pair[1].elevation as f64 - pair[0].elevation as f64;
            ascent += delta.max(0.0);
            descent += (-delta).max(0.0);
        }
    }
    Ok((ascent.round() as u32, descent.round() as u32))
}

/// The number of points that `sample` writes for `shape`.
pub fn resampled_len(shape: &[Point]) -> usize {
    shape.windows(2).map(|pair| pieces(pair[0], pair[1])).sum::<usize>() + usize::from(!shape.is_empty())
}

/// The pieces of 20 m at most between two shape points.
fn pieces(a: Point, b: Point) -> usize {
    (a.distance(b) / 20.0).ceil().max(1.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reverse_of_a_shape_gets_the_same_points() {
        // At the prime meridian, points 3 and 7 of the 10 pieces of this road round to another
        // longitude when they are interpolated from the other end.
        let point = |lat, lon| Point { lat, lon, elevation: NO_ELEVATION };
        let forward = [point(51_477_113, -711), point(51_475_760, 734)];
        let backward = [forward[1], forward[0]];
        let sampled = |shape: &[Point]| {
            let mut points = vec![Point::default(); resampled_len(shape)];
            let height = |p: Point| Ok(Some(20.0 + f64::from(p.lon) / 7.0));
            let climb = sample(shape, false, height, &mut points).unwrap();
            (points, climb)
        };
        let ((points, (ascent, descent)), (mut reversed, climb)) = (sampled(&forward), sampled(&backward));
        reversed.reverse();
        assert_eq!(points.len(), 11);
        assert_eq!(reversed, points);
        assert_eq!(climb, (descent, ascent));
    }
}
