use super::*;

/// A generated path already lies on the graph. Keep the start and all tips fixed,
/// bisecting only legs where routing takes a different path.
pub(in crate::catalog) fn plan<H: Host>(
    router: &mut Router<H>,
    profile: &str,
    line: &[P],
    tips: &[usize],
    limits: &mut Limits,
) -> Result<shape::Plan, Failure> {
    let expected: Vec<_> = line.iter().map(|&[lon, lat]| Point { lon, lat, elevation: 0. }).collect();
    let along = geometry::cumulative(&expected);
    let total = *along.last().unwrap();
    let mut pins = vec![0, line.len() - 1];
    pins.extend(tips);
    for f in [1. / 3., 2. / 3.] {
        pins.push(along.partition_point(|&d| d < total * f).clamp(1, line.len() - 2));
    }
    let mut route = |profile: &str, points: &[P], turns: &[usize]| {
        if limits.calls >= limits.max_calls {
            return Err(Failure::Budget);
        }
        limits.calls += 1;
        router.route(&shape::request(profile, points, turns.to_vec()), &limits.control).map_err(|_| Failure::Check)
    };
    loop {
        pins.sort_unstable();
        pins.dedup();
        if pins.len() > shape::MAX_VIA + 2 {
            return Err(Failure::TooManyPoints);
        }
        let mut points: Vec<_> = pins.iter().map(|&k| line[k]).collect();
        let turns: Vec<_> = tips.iter().map(|k| pins.binary_search(k).unwrap()).collect();
        let routed = route(profile, &points, &turns)?;
        let mut add = vec![];
        for (leg, w) in routed.legs.iter().zip(pins.windows(2)) {
            let (i, j) = (w[0], w[1]);
            let actual = &routed.points[leg.from_index..=leg.to_index];
            if actual.len() < 2 {
                return Err(Failure::Check);
            }
            let ds = geometry::cumulative(actual);
            let d = along[j] - along[i];
            if (ds.last().unwrap() - d).abs() <= 2.
                && (i..=j).all(|k| geometry::at(actual, &ds, along[k] - along[i]).distance(expected[k]) <= 2.)
            {
                continue;
            }
            if j <= i + 1 {
                return Err(Failure::Check);
            }
            add.push(along.partition_point(|&s| s < along[i] + d / 2.).clamp(i + 1, j - 1));
        }
        if add.is_empty() {
            for (p, leg) in points.iter_mut().zip(&routed.legs) {
                let a = routed.points[leg.from_index];
                *p = [a.lon, a.lat];
            }
            *points.last_mut().unwrap() = points[0];
            let mut replay = route(profile, &points, &turns)?;
            // Explore opens T1 and T2 walks with the balanced hiking profile.
            if !replay.pieces().any(|piece| matches!(piece.sac_scale, Some(3..=6))) {
                replay = route("hiking", &points, &turns)?;
            }
            if replay.legs.iter().zip(&points).any(|(leg, &p)| {
                let at = replay.points[leg.from_index];
                [at.lon, at.lat] != p
            }) {
                return Err(Failure::Check);
            }
            return Ok(shape::Plan { route: replay, points, turnarounds: turns });
        }
        pins.extend(add);
    }
}
