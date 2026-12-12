//! Cross sections of the terrain normal to the walking direction.

use planner_router::geometry::{at, cumulative, METRES_PER_UDEG};
use planner_router::model::Point;
use planner_router::shape::P;
use std::ops::Range;

use super::shares::{percent, CANOPY_SHARE};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ridge {
    pub metres: u32,
    pub longest: u32,
    pub canopy_pct: Option<u8>,
}

impl Ridge {
    pub fn cover(&mut self, forest: &[Option<bool>]) {
        let known = forest.iter().flatten();
        let count = known.clone().count();
        self.canopy_pct = (count > 0 && count as f64 >= CANOPY_SHARE * forest.len() as f64)
            .then(|| percent(known.filter(|&&wood| wood).count() as u32, count as u32));
    }
}

type Height = Result<Option<f64>, String>;

fn section(mid: P, a: P, b: P, height: &mut impl FnMut(P) -> Height) -> Result<Option<bool>, String> {
    let north = METRES_PER_UDEG;
    let east = north * (mid[1] as f64 * 1e-6).to_radians().cos();
    let dx = (b[0] - a[0]) as f64 * east;
    let dy = (b[1] - a[1]) as f64 * north;
    let length = dx.hypot(dy);
    if length < 30.0 {
        return Ok(Some(false));
    }
    let side =
        |m: f64| [mid[0] - (dy / length * m / east).round() as i32, mid[1] + (dx / length * m / north).round() as i32];
    let Some(top) = height(mid)? else { return Ok(None) };
    let mut drops = [0.0; 4];
    for (drop, m) in drops.iter_mut().zip([80., 120., 180., 240.]) {
        let (Some(left), Some(right)) = (height(side(m))?, height(side(-m))?) else { return Ok(None) };
        *drop = top - left.max(right);
    }
    let passes = drops.into_iter().zip([10., 16., 24., 32.]).filter(|(d, floor)| d >= floor).count();
    Ok(Some(drops[0] >= -5. && drops[1] >= 0. && passes >= 2))
}

/// Smooth and bridge only within contiguous stretches of known terrain.
fn runs(raw: &[Option<bool>], step: f64) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    for known in raw.split(Option::is_none) {
        for i in 0..known.len() {
            let window = &known[i.saturating_sub(4)..(i + 5).min(known.len())];
            if window.iter().filter(|&&v| v == Some(true)).count() * 5 < window.len() * 3 {
                continue;
            }
            let at = start + i;
            match spans.last_mut() {
                Some(span) if span.end >= start && (at - span.end) as f64 * step <= 100. => span.end = at + 1,
                _ => spans.push(at..at + 1),
            }
        }
        start += known.len() + 1;
    }
    spans.retain(|span| span.len() as f64 * step >= 200.);
    spans
}

/// Return only the retained bin centres for the batched canopy lookup.
pub fn measure(line: &[P], length: f64, mut height: impl FnMut(P) -> Height) -> Result<(Ridge, Vec<P>), String> {
    if length < 200. || line.len() < 2 {
        return Ok(Default::default());
    }
    let points: Vec<_> = line.iter().map(|&[lon, lat]| Point { lon, lat, elevation: 0. }).collect();
    let along = cumulative(&points);
    let count = (length / 25.).round() as usize;
    let step = length / count as f64;
    let spacing = along[along.len() - 1] / count as f64;
    let sample = |d| {
        let p = at(&points, &along, d);
        [p.lon, p.lat]
    };
    let mut centres = Vec::with_capacity(count);
    let mut raw = Vec::with_capacity(count);
    for i in 0..count {
        let d = (i as f64 + 0.5) * spacing;
        let mid = sample(d);
        centres.push(mid);
        raw.push(section(mid, sample(d - 80.), sample(d + 80.), &mut height)?);
    }
    let spans = runs(&raw, step);
    let longest = spans.iter().map(|s| s.len()).max().unwrap_or(0);
    let retained: Vec<_> = spans.into_iter().flat_map(|s| centres[s].iter().copied()).collect();
    let metres = |n: usize| (n as f64 * step).round() as u32;
    Ok((Ridge { metres: metres(retained.len()), longest: metres(longest), canopy_pct: None }, retained))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_must_fall_away() {
        let line = [[0, 0], [0, 9000]];
        let ridge = |[x, _]: P| Ok(Some(1000. - x.abs() as f64 * 0.025));
        let (mut measured, samples) = measure(&line, 1000., ridge).unwrap();
        assert_eq!((measured.metres, measured.longest, samples.len()), (1000, 1000, 40));
        let mut trees = [Some(true); 40];
        trees[..5].fill(None);
        measured.cover(&trees);
        assert_eq!(measured.canopy_pct, None);
        trees[4..13].fill(Some(false));
        measured.cover(&trees);
        assert_eq!(measured.canopy_pct, Some(75));
        let slope = |[x, _]: P| Ok(Some(1000. - x as f64 * 0.025));
        assert_eq!(measure(&line, 1000., slope).unwrap().0.metres, 0);
        assert_eq!(measure(&line, 1000., |_| Ok(None)).unwrap().0.metres, 0);
    }

    #[test]
    fn short_dips_bridge_but_missing_data_breaks_a_run() {
        let mut raw = [Some(true); 40];
        raw[12..14].fill(Some(false));
        raw[25] = None;
        raw[33] = None;
        assert_eq!(runs(&raw, 25.), vec![0..25]);
        raw[25] = Some(true);
        assert_eq!(runs(&raw, 25.), vec![0..33]);
    }
}
