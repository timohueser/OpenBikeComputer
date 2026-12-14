//! Sidewalks on road bridges, before a span splits into deck and approach ways.
//! Both callers use east/south coordinates in their own frame and heights in metres.

/// A ground arm leaving a bridge end. The bits follow the source line.
pub struct Arm {
    pub at: [f64; 2],
    pub class: u8,
    pub back: bool,
    pub bits: u8,
}

/// A paved beam road or an explicitly mapped sidewalk bridge (walk_m zero).
pub struct Span {
    /// x, y, elevation and bank at each source vertex.
    pub points: Vec<[f64; 4]>,
    pub unit: f64,
    pub half_m: f64,
    pub walk_m: f64,
    pub class: u8,
    pub layer: i8,
    pub storey: u8,
}

/// Replace this sidewalk span with the host's walk and land its two ground arms there.
pub struct Join {
    pub path: usize,
    pub ends: [(usize, [f64; 3]); 2],
}

fn reverse(bits: u8) -> u8 {
    (bits >> 1) | ((bits & 1) << 1)
}

impl Span {
    fn end(&self, k: usize) -> [f64; 4] {
        self.points[k * (self.points.len() - 1)]
    }

    /// The unique through arm of this class at each end, in source order.
    fn arms(&self, arms: &[Arm]) -> [Option<usize>; 2] {
        [0, 1].map(|k| {
            let at = self.end(k);
            let mut found = arms.iter().enumerate().filter(|(_, a)| a.class == self.class && a.at == at[..2]);
            let (i, _) = found.next()?;
            found.next().is_none().then_some(i)
        })
    }

    /// A separately traced sidewalk must follow the same kerb for the whole
    /// crossing, including staggered ends. Independent slabs may be parallel.
    fn side(&self, path: &Span) -> Option<(u8, bool)> {
        if self.layer != path.layer || self.storey != path.storey || path.half_m * 2.0 > self.walk_m {
            return None;
        }
        let [x, y, z, _] = self.end(0);
        let [bx, by, bz, _] = self.end(1);
        let (dx, dy) = (bx - x, by - y);
        let len = libm::hypot(dx, dy) * self.unit;
        let scale = self.unit * self.unit / len;
        let local =
            |[px, py, ..]: [f64; 4]| [((px - x) * dx + (py - y) * dy) * scale, ((px - x) * dy - (py - y) * dx) * scale];
        // Stay below the baker's first footbridge pier and within the straight
        // road's alignment tolerance. A separate support needs its own deck.
        if len <= self.half_m * 2.0
            || len + 2.0 * self.half_m > 30.0
            || self.points.iter().any(|&p| {
                let [along, side] = local(p);
                side.abs() > 0.05 || (p[2] - z - (bz - z) * along / len).abs() > 0.1
            })
        {
            return None;
        }
        let [a, b] = [0, 1].map(|i| local(path.end(i))[0]);
        let sign = local(path.end(0))[1].signum();
        if a.min(b).abs() > self.half_m || (a.max(b) - len).abs() > self.half_m {
            return None;
        }
        let mut last = local(path.end(0));
        for &p in &path.points {
            let [along, side] = local(p);
            let height = z + (bz - z) * (along / len).clamp(0.0, 1.0);
            // A turn over 15 degrees can be a path leaving or crossing the road.
            if (along - last[0]) * (b - a) < 0.0
                || (side - last[1]).abs() > (along - last[0]).abs() * 0.268
                || (side * sign - self.half_m).abs() > path.half_m
                || (p[2] - height).abs() >= 1.0
            {
                return None;
            }
            last = [along, side];
        }
        Some((if sign > 0.0 { 1 } else { 2 }, a > b))
    }

    /// The path meets the middle of the lowered sidewalk at the banked kerb.
    /// Overlap the square ends slightly to accommodate different end normals.
    fn landing(&self, end: usize, side: u8) -> [f64; 3] {
        let [x, y, z, bank] = self.end(end);
        let [a, b, ..] = self.end(0);
        let [c, d, ..] = self.end(1);
        let (dx, dy) = (c - a, d - b);
        let len = libm::hypot(dx, dy) * self.unit;
        let sign = if side == 1 { 1.0 } else { -1.0 };
        let across = sign * (self.half_m + self.walk_m / 2.0);
        let along = if end == 0 { 0.1 } else { -0.1 };
        [x + (dy * across + dx * along) / len, y + (-dx * across + dy * along) / len, z + sign * self.half_m * bank]
    }
}

/// Intersect the two outward masks in the span's direction. At a split,
/// follow the unique next deck until the ground or an ambiguous joint.
pub fn resolve(spans: &[Span], arms: &[Arm]) -> (Vec<u8>, Vec<Join>) {
    let ends: Vec<_> = spans.iter().map(|s| s.arms(arms)).collect();
    let landing = |mut i: usize, mut end: usize| {
        for _ in 0..spans.len() {
            let road = &spans[i];
            let at = road.end(end);
            let mut next = spans.iter().enumerate().filter(|(j, s)| {
                *j != i
                    && s.class == road.class
                    && s.layer == road.layer
                    && s.storey == road.storey
                    && (s.end(0)[..3] == at[..3] || s.end(1)[..3] == at[..3])
            });
            if let Some(k) = ends[i][end] {
                let a = &arms[k];
                return if next.next().is_some() {
                    0
                } else if a.back {
                    reverse(a.bits)
                } else {
                    a.bits
                };
            }
            let Some((j, s)) = next.next().filter(|_| next.next().is_none()) else { return 0 };
            end = usize::from(s.end(0)[..3] == at[..3]);
            i = j;
        }
        0
    };
    let roads = || spans.iter().enumerate().filter(|(_, s)| s.walk_m > 0.0);
    let mut masks = vec![0; spans.len()];
    for (i, _) in roads() {
        masks[i] = reverse(landing(i, 0)) & landing(i, 1);
    }
    let mut joins = Vec::new();
    for (i, path) in spans.iter().enumerate().filter(|(_, s)| s.walk_m == 0.0) {
        let [Some(a), Some(b)] = ends[i] else { continue };
        let mut matches =
            roads().filter(|(j, _)| !ends[*j].contains(&None)).filter_map(|(j, road)| Some((j, road.side(path)?)));
        let Some((j, (side, back))) = matches.next().filter(|_| matches.next().is_none()) else { continue };
        if spans
            .iter()
            .enumerate()
            .any(|(k, s)| k != i && s.walk_m == 0.0 && spans[j].side(s).is_some_and(|(other, _)| other == side))
        {
            continue;
        }
        masks[j] |= side;
        joins.push(Join {
            path: i,
            ends: [(a, spans[j].landing(usize::from(back), side)), (b, spans[j].landing(usize::from(!back), side))],
        });
    }
    (masks, joins)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(a: f64, b: f64, y: f64, z: f64) -> Span {
        let road = y == 0.0;
        Span {
            points: [a, b].map(|x| [x, y, z, 0.04]).to_vec(),
            unit: 1.0,
            half_m: if road { 2.5 } else { 0.6 },
            walk_m: if road { 1.5 } else { 0.0 },
            class: u8::from(road),
            layer: 1,
            storey: 1,
        }
    }

    fn arm(x: f64, y: f64, back: bool, bits: u8) -> Arm {
        Arm { at: [x, y], class: u8::from(y == 0.0), back, bits }
    }

    #[test]
    fn both_landings_must_agree_in_each_spans_frame() {
        let spans = [span(0., 6., 0., 0.), span(12., 6., 0., 0.)];
        let mut arms = [arm(0., 0., true, 1), arm(12., 0., true, 2)];
        assert_eq!(resolve(&spans, &arms).0, [1, 2]);
        assert_eq!(resolve(&spans, &arms[..1]).0, [0, 0]);
        arms[1].bits = 1;
        assert_eq!(resolve(&spans, &arms).0, [0, 0]);
        arms[0].bits = 3;
        assert_eq!(resolve(&spans, &arms).0, [2, 1]);
    }

    #[test]
    fn a_reversed_mapped_walk_lands_at_the_banked_kerb_only_with_both_approaches() {
        let spans = [span(0., 10., 0., 10.), span(9., -2., -2.8, 9.3)];
        let arms = [arm(0., 0., true, 0), arm(10., 0., false, 2), arm(9., -2.8, false, 0), arm(-2., -2.8, true, 0)];
        let (masks, joins) = resolve(&spans, &arms);
        assert_eq!(masks, [1, 0]);
        assert_eq!(joins[0].ends, [(2, [9.9, -3.25, 10.1]), (3, [0.1, -3.25, 10.1])]);
        assert!(resolve(&spans, &arms[..3]).1.is_empty());
    }

    #[test]
    fn parallel_is_insufficient_even_for_a_sidewalk() {
        let road = span(0., 10., 0., 10.);
        assert!(road.side(&span(0., 10., -3.2, 10.)).is_none());
        assert!(road.side(&span(0., 10., 2.8, 8.7)).is_none());
        assert!(road.side(&span(4., 14., 2.8, 10.)).is_none());
        assert!(road.side(&Span { layer: 2, ..span(0., 10., 2.8, 10.) }).is_none());
        let mut path = span(0., 10., 2.8, 10.);
        path.points.insert(1, [5., 4., 10., 0.]);
        assert!(road.side(&path).is_none());
    }
}
