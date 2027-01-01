//! Possible closures: why a rider may have no access to a road that the router keeps open. The last
//! kind is no closure: it names an open road that a rider may want to avoid.
use serde::{Deserialize, Serialize};

/// What a route reports about a road that the router keeps open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// `access=permit`.
    Permit,
    /// `access=private`.
    Private,
    /// `agricultural` or `forestry`.
    Farm,
    /// `use_sidepath`: the mode should use a parallel path.
    Sidepath,
    /// `discouraged`.
    Discouraged,
    /// Access for another group, such as `customers`, `residents` or `psv`.
    Limited,
    /// A conditional restriction that names only months, days or seasons.
    Seasonal,
    /// Any other conditional restriction, such as `wet` or `Mo-Fr 07:00-19:00`.
    Conditional,
    /// An access value or a barrier that the router does not know, a reversible one-way, or a way that
    /// is open to walkers by its `foot` tag alone.
    Unclear,
    /// A gate with `locked=yes`.
    Locked,
    /// A mapper wrote in a note that the way is shut; the condition is the note.
    Reported,
    /// A main road with a limit over 50 km/h where no place for a cyclist is mapped; the condition
    /// is the limit in km/h.
    MainRoad,
}

impl Kind {
    /// Every kind in the order of the enum: a route package stores the place in this list.
    pub const ALL: [Kind; 12] = [
        Kind::Permit,
        Kind::Private,
        Kind::Farm,
        Kind::Sidepath,
        Kind::Discouraged,
        Kind::Limited,
        Kind::Seasonal,
        Kind::Conditional,
        Kind::Unclear,
        Kind::Locked,
        Kind::Reported,
        Kind::MainRoad,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Closure {
    pub kind: Kind,
    /// The OSM condition, or the OSM access value or tag for the other kinds. An entry of `MainRoad`
    /// has the limit.
    pub condition: String,
}

/// The closures of one road: `(modes, closure)` entries, such as `(BIKE, Seasonal "Nov-May")`.
pub type Set = Vec<(u8, Closure)>;
