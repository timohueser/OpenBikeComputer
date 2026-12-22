//! Possible closures: why a rider may have no access to a road that the router keeps open.
use serde::{Deserialize, Serialize};

/// Why the rider may have no access to a road that the router keeps open.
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
}

impl Kind {
    /// Every kind in the order of the enum: a route package stores the place in this list.
    pub const ALL: [Kind; 11] = [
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
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Closure {
    pub kind: Kind,
    /// The OSM condition, or the OSM access value or tag for the other kinds.
    pub condition: String,
}

/// The closures of one road: `(modes, closure)` entries, such as `(BIKE, Seasonal "Nov-May")`.
pub type Set = Vec<(u8, Closure)>;
