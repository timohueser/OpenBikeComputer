//! The water areas of a cell's input: the lakes (ponds and reservoirs too) and the rivers' areas. A tile holds a copy
//! of each polygon that meets its buffered square, so a point reads the copy of the tile that owns it: inside the
//! tile's square that copy is the polygon itself, and two cells that read the tile give the point the same answer.
//! A point in no tile that the cell reads lies in no area: it lies past every reach of the cell's faces.

use std::collections::BTreeMap;

use crate::tile::{tile_square, Geometry};
use crate::CellInput;

/// The kinds of the water areas. A stream drawn as a line is none.
const KINDS: [&str; 2] = ["lake", "river-area"];
/// The height of a row of edges, in frame units (about 13 m).
const ROW: f64 = 8192.0;

/// A polygon's copy in one tile: the tile's square and the edges of its rings by row, in frame units from the cell's
/// origin.
type TileCopy = ([f64; 4], BTreeMap<i64, Vec<[[f64; 2]; 2]>>);

pub struct WaterAreas(Vec<TileCopy>);

fn row_of(y: f64) -> i64 {
    libm::floor(y / ROW) as i64
}

impl WaterAreas {
    pub fn new(input: &CellInput) -> WaterAreas {
        let o = input.key.origin();
        let mut copies: Vec<TileCopy> = Vec::new();
        for f in input.features.iter().filter(|f| f.geometry == Geometry::Area && KINDS.contains(&f.kind.as_str())) {
            for part in &f.parts {
                // A polygon's outer ring comes first, then its holes.
                if part.outer {
                    let [x0, y0, x1, y1] = tile_square(part.tile);
                    copies.push(([x0 - o.x, y0 - o.y, x1 - o.x, y1 - o.y].map(|v| v as f64), BTreeMap::new()));
                }
                let rows = &mut copies.last_mut().expect("an outer ring first").1;
                let pts: Vec<[f64; 2]> = part.points.iter().map(|p| [(p.x - o.x) as f64, (p.y - o.y) as f64]).collect();
                for (&a, &b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                    for row in row_of(a[1].min(b[1]))..=row_of(a[1].max(b[1])) {
                        rows.entry(row).or_default().push([a, b]);
                    }
                }
            }
        }
        WaterAreas(copies)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether q (frame units from the cell's origin) lies in a water area. The test is a sign of a product of
    /// differences, exact for points on the half-unit grid: two cells, whose origins differ, agree.
    pub fn holds(&self, q: [f64; 2]) -> bool {
        let row = row_of(q[1]);
        // Whether the edge crosses the ray from q toward +x.
        let crosses = |&[a, b]: &[[f64; 2]; 2]| {
            let c = (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            (a[1] > q[1]) != (b[1] > q[1]) && if b[1] > a[1] { c > 0.0 } else { c < 0.0 }
        };
        self.0.iter().any(|([x0, y0, x1, y1], rows)| {
            (*x0..*x1).contains(&q[0])
                && (*y0..*y1).contains(&q[1])
                && rows.get(&row).is_some_and(|edges| edges.iter().filter(|e| crosses(e)).count() % 2 == 1)
        })
    }
}
