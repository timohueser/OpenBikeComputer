//! Screen-space occupancy for map point marks.
//!
//! The reserved chrome goes in first. A mark is then accepted only when its box clears the chrome
//! and, grown by the margin of the call, clears every mark already placed. A mark that does not
//! fit is dropped, never moved.
//!
//! The stored box is the raw one, not the grown one, so the clear space a mark keeps is the margin
//! of its own call. This holds marks apart from each other only: a mark may sit flush against
//! reserved chrome, which is the ink the margin protects.
//!
//! A mark may hang over a panel edge, and the box keeps its whole width there. The result depends
//! only on the order of the calls, so the caller offers its marks best first. The arithmetic is
//! integer only, with the edges in `i64`, so a box near `i32::MAX` cannot wrap.

use embedded_graphics::primitives::Rectangle;

/// How many boxes one frame can hold: the reserved chrome of [`super::RESERVED`], the map icons
/// and the settlement names. The list is transient stack inside the draw pass.
const MAX_PLACED: usize = super::RESERVED + crate::map_icons::DRAW_LIMIT + crate::settlements::MAX_LABELS;

/// `(left, top, right, bottom)` of a box, in `i64`.
type Edges = (i64, i64, i64, i64);

/// The boxes one frame has given away.
pub(crate) struct PointPlacement {
    /// How many leading `occupied` boxes are reserved chrome, which takes no margin.
    reserved: usize,
    occupied: heapless::Vec<Rectangle, MAX_PLACED>,
}

impl PointPlacement {
    /// Start with the boxes the map chrome owns. A reserved box past the capacity is dropped,
    /// because a full list refuses every mark anyway.
    pub(crate) fn new(reserved: &[Rectangle]) -> Self {
        let mut occupied = heapless::Vec::new();
        for r in reserved {
            if occupied.push(*r).is_err() {
                break;
            }
        }
        Self { reserved: occupied.len(), occupied }
    }

    /// Accept `r` and keep it, or refuse it. An empty box, and every box once the list is full,
    /// are refused. Against another mark the test grows `r` by `margin` pixels on each side, and a
    /// negative margin counts as zero. Against reserved chrome it uses `r` itself.
    pub(crate) fn try_place(&mut self, r: Rectangle, margin: i32) -> bool {
        if self.occupied.is_full() || r.size.width == 0 || r.size.height == 0 {
            return false;
        }
        let (l, t, right, bottom) = edges(r);
        let m = i64::from(margin.max(0));
        let probe = (l - m, t - m, right + m, bottom + m);
        let hits = self.occupied.iter().enumerate().any(|(i, o)| {
            let test = if i < self.reserved { (l, t, right, bottom) } else { probe };
            overlaps(test, edges(*o))
        });
        if hits {
            return false;
        }
        self.occupied.push(r).is_ok()
    }
}

fn edges(r: Rectangle) -> Edges {
    let (l, t) = (i64::from(r.top_left.x), i64::from(r.top_left.y));
    (l, t, l + i64::from(r.size.width), t + i64::from(r.size.height))
}

/// The standard axis-aligned test: boxes that only share an edge do not overlap.
fn overlaps(a: Edges, b: Edges) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::prelude::{Point, Size};

    fn r(x: i32, y: i32, w: u32, h: u32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(w, h))
    }

    /// Whether `a` grown by `m` on each side and `b` share a pixel, by listing the pixels of `b`.
    fn shares_a_pixel(a: Rectangle, m: i32, b: Rectangle) -> bool {
        let (ax, ay) = (a.top_left.x - m, a.top_left.y - m);
        let (aw, ah) = (a.size.width as i32 + 2 * m, a.size.height as i32 + 2 * m);
        (0..b.size.width as i32).any(|dx| {
            (0..b.size.height as i32).any(|dy| {
                let (x, y) = (b.top_left.x + dx, b.top_left.y + dy);
                (ax..ax + aw).contains(&x) && (ay..ay + ah).contains(&y)
            })
        })
    }

    /// Equivalence with a naive placer: reserved boxes refuse a mark that shares a pixel with them,
    /// placed marks refuse a mark that comes within the new call's margin, and an empty mark is
    /// refused. The boxes are small and dense, and may hang past the panel edge.
    #[test]
    fn placement_matches_a_pixel_oracle() {
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let boxes = |next: &mut dyn FnMut(u32) -> u32| r(next(40) as i32 - 8, next(40) as i32 - 8, next(9), next(9));
        for _ in 0..400 {
            // Reserved chrome is never empty: an empty box here refuses a mark across it, where
            // the oracle sees no pixel.
            let reserved: heapless::Vec<Rectangle, 4> =
                (0..next(4)).map(|_| boxes(&mut next)).filter(|b| b.size.width > 0 && b.size.height > 0).collect();
            let mut p = PointPlacement::new(&reserved);
            let mut placed: heapless::Vec<Rectangle, 16> = heapless::Vec::new();
            for _ in 0..12 {
                let mark = boxes(&mut next);
                let margin = next(9) as i32 - 2;
                let empty = mark.size.width == 0 || mark.size.height == 0;
                let expect = !empty
                    && !reserved.iter().any(|&c| shares_a_pixel(mark, 0, c))
                    && !placed.iter().any(|&o| shares_a_pixel(mark, margin.max(0), o));
                assert_eq!(
                    p.try_place(mark, margin),
                    expect,
                    "{mark:?} margin {margin} against {reserved:?} and {placed:?}"
                );
                if expect {
                    let _ = placed.push(mark);
                }
            }
        }
    }

    #[test]
    fn a_full_placer_refuses_every_mark() {
        let mut p = PointPlacement::new(&[]);
        for i in 0..MAX_PLACED as i32 {
            assert!(p.try_place(r(0, i * 20, 10, 10), 0), "box {i} fits");
        }
        assert!(!p.try_place(r(200, 200, 10, 10), 0), "a clear box is refused once the list is full");
    }

    #[test]
    fn edges_near_i32_max_do_not_wrap() {
        let mut p = PointPlacement::new(&[]);
        assert!(p.try_place(r(i32::MAX - 5, i32::MAX - 5, 10, 10), 0));
        assert!(!p.try_place(r(i32::MAX - 3, i32::MAX - 3, 10, 10), 0), "the overlap is still seen");
        assert!(!p.try_place(r(i32::MAX - 100, i32::MAX - 100, 10, 10), i32::MAX), "a huge margin does not wrap");
    }
}
