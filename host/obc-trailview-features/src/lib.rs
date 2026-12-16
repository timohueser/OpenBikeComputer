//! The TrailView feature tiles of a region, the `planner/trailview-features` step of `obc data`
//! ([`step`]): the OSM objects of the kind table ([`kinds`], [`osm`]), with the levels of rivers and
//! lakes ([`water`]), the heights of roads, paths, tracks, bridges and tunnels ([`roads`]) from the
//! master terrain ([`terrain`]), the lifts ([`lifts`]), the railway furniture ([`rails`]), the
//! summit crosses ([`summits`]), the bridges and tunnels ([`structures`]) and the sea ([`sea`]), cut
//! into tiles ([`tiles`]) of a PMTiles archive ([`pmtiles`]), after the census of their heights ([`gate`]).
//! `specs/trailview-features.md` defines the archive.

use std::collections::BTreeMap;

pub mod bake;
mod barriers;
mod crossings;
mod gate;
mod geometry;
pub mod kinds;
mod levels;
mod lifts;
mod osm;
pub mod parts;
mod pmtiles;
mod rails;
mod roads;
mod sea;
pub mod stamps;
pub mod step;
mod structures;
mod summits;
pub mod terrain;
mod tiles;
mod water;

pub use obc_trailview_parts::EQUATOR_M;

/// Metres per world unit at world row y: the Mercator scale.
pub fn metres(y: f64) -> f64 {
    EQUATOR_M * (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().cos()
}

/// World units covering a metric reach at every row from y0 to y1.
fn world_reach(reach_m: f64, y0: f64, y1: f64) -> f64 {
    reach_m / metres(y0).min(metres(y1))
}

/// Web Mercator coordinates in [0, 1], y down.
pub fn world(lon: f64, lat: f64) -> [f64; 2] {
    [(lon + 180.0) / 360.0, (1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0]
}

/// Latitude and longitude of a world point.
pub fn degrees([x, y]: [f64; 2]) -> [f64; 2] {
    [(std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees(), x * 360.0 - 180.0]
}

/// Heights in metres at world points (x, y in [0, 1], y down); NaN where unknown.
pub trait Terrain: Sync {
    fn heights(&self, points: &[[f64; 2]]) -> Vec<f64>;

    /// The deepest zoom of its tiles.
    fn top(&self) -> u32 {
        13
    }

    fn height(&self, point: [f64; 2]) -> f64 {
        self.heights(&[point])[0]
    }

    /// The heights of its 512 px tile z/x/y, row by row from north, NaN where unknown; None where it has no tile.
    fn tile(&self, z: u8, x: u32, y: u32) -> Option<std::sync::Arc<Vec<f32>>>;
}

/// Heights at points alone: it has no tiles, so the levels of a bake on it read no terrain.
impl<F: Fn(f64, f64) -> f64 + Sync> Terrain for F {
    fn heights(&self, points: &[[f64; 2]]) -> Vec<f64> {
        points.iter().map(|&[x, y]| self(x, y)).collect()
    }

    fn tile(&self, _z: u8, _x: u32, _y: u32) -> Option<std::sync::Arc<Vec<f32>>> {
        None
    }
}

/// The OSM tags that a feature keeps.
pub type Tags = BTreeMap<String, String>;

/// The bits of `Plan::side`: the way from a vertex back along its line, and the way on.
pub const SIDE_BACK: u8 = 1;
pub const SIDE_ON: u8 = 2;
/// The bits of `Plan::walk`: a sidewalk left and right of the line's direction.
pub const WALK_LEFT: u8 = 1;
pub const WALK_RIGHT: u8 = 2;

/// The alignment of a line at a vertex, in the direction of the line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plan {
    /// The heading of the curve in radians: the angle from x to y of world coordinates.
    pub tangent: f64,
    /// Rise per metre.
    pub grade: f64,
    /// Rise per metre to the left.
    pub bank: f64,
    /// Metres that the half-width of a road gains.
    pub widen: f64,
    /// Metres along its stroke. It falls along a way that runs against its stroke.
    pub along: f64,
    /// A vertex that a river or a stream shares: it lies on a whole tile unit, as theirs do.
    pub whole: bool,
    /// The ways out of the vertex that leave its junction as a side: `SIDE_BACK` and `SIDE_ON`.
    pub side: u8,
    /// The sides of the segment from the vertex on that have a sidewalk: `WALK_LEFT` and `WALK_RIGHT`.
    pub walk: u8,
    /// A ground path end placed on a bridge sidewalk.
    pub landed: bool,
    /// The vertex lies on a bed on the ground (`roads::rows::beds`): a follower's, or an end of its leader's segment at
    /// a follower's foot, within `APART_M` of the leader. A segment whose ends both have it lies at grade with the
    /// way beside it.
    pub level: bool,
}

/// A point, a line or a ring of a feature, in world coordinates, with a height per point (NaN where
/// unknown) or none, and the alignment per point of a line that the road solver sets. An outer ring
/// precedes its holes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub outer: bool,
    pub points: Vec<[f64; 2]>,
    pub z: Option<Vec<f64>>,
    pub plan: Option<Vec<Plan>>,
}
