/// The place categories of `planner/search/place-kinds.json`.
pub const POI_CATEGORY_COUNT: u8 = 15;
/// The summits are also the landmark index of Peak View.
pub const SUMMIT_CATEGORY_ID: u8 = PoiCategory::Peak.id();
pub const SUMMIT_SUBTYPE_ID: u8 = subtype_of_kind("summit");
pub const SUMMIT_ELEVATION_UNKNOWN: i16 = i16::MIN;
/// Settlement names share the POI spatial index, outside the place categories.
pub const SETTLEMENT_CATEGORY_ID: u8 = 9;
pub const SETTLEMENT_SUBTYPE_CITY: u8 = POI_SUBTYPES.len() as u8 + 1;
pub const SETTLEMENT_SUBTYPE_TOWN: u8 = SETTLEMENT_SUBTYPE_CITY + 1;
pub const SETTLEMENT_SUBTYPE_VILLAGE: u8 = SETTLEMENT_SUBTYPE_CITY + 2;
pub const SETTLEMENT_SUBTYPE_HAMLET: u8 = SETTLEMENT_SUBTYPE_CITY + 3;
/// The record payload when the source gives no population. Every other value is a population in
/// hundreds of people, so `0xFFFE` is the largest the payload can hold.
pub const SETTLEMENT_POPULATION_UNKNOWN: u16 = 0xFFFF;
pub const POI_RECORD_LEN: usize = 64;
/// OSM identity: top two bits are node=1, way=2, relation=3; lower 62 bits are the ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SourceId(pub u64);

impl SourceId {
    pub const fn is_valid(self) -> bool {
        self.0 >> 62 != 0 && self.0 & ((1 << 62) - 1) != 0
    }

    pub const fn osm(kind: u8, id: u64) -> Self {
        if kind == 0 || kind > 3 || id == 0 || id >= 1 << 62 {
            Self(0)
        } else {
            Self((kind as u64) << 62 | id)
        }
    }
}

/// An explicit source-topology approach. Profile bits index the installed map's profile table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoiApproach {
    pub source: SourceId,
    pub lat: i32,
    pub lon: i32,
    pub profile_mask: u8,
}

/// Fixed metadata shared by place and landmark records. Identity is scoped to the map revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoiMetadata {
    pub source: SourceId,
    pub approach: Option<PoiApproach>,
}

impl PoiMetadata {
    pub const LEN: usize = 28;

    pub fn encode(self) -> [u8; Self::LEN] {
        let mut bytes = [0; Self::LEN];
        bytes[..8].copy_from_slice(&self.source.0.to_le_bytes());
        if let Some(a) = self.approach {
            bytes[8..16].copy_from_slice(&a.source.0.to_le_bytes());
            bytes[16..20].copy_from_slice(&a.lat.to_le_bytes());
            bytes[20..24].copy_from_slice(&a.lon.to_le_bytes());
            bytes[24] = a.profile_mask;
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::LEN || bytes[25..].iter().any(|b| *b != 0) {
            return None;
        }
        let source = SourceId(u64::from_le_bytes(bytes[..8].try_into().ok()?));
        let access = SourceId(u64::from_le_bytes(bytes[8..16].try_into().ok()?));
        if !source.is_valid() {
            return None;
        }
        let approach = if access.0 != 0 {
            if access.0 >> 62 != 1 || !access.is_valid() || bytes[24] == 0 {
                return None;
            }
            let lat = i32::from_le_bytes(bytes[16..20].try_into().ok()?);
            let lon = i32::from_le_bytes(bytes[20..24].try_into().ok()?);
            if !crate::geo::valid_position(lon, lat) {
                return None;
            }
            Some(PoiApproach { source: access, lat, lon, profile_mask: bytes[24] })
        } else {
            if bytes[16..25].iter().any(|b| *b != 0) {
                return None;
            }
            None
        };
        Some(Self { source, approach })
    }
}

pub const POI_NAME_LEN: usize = 24;
pub const POI_HOURS_REF_NONE: u16 = 0xFFFF;
pub const POI_HOURS_BLOB_LEN: usize = 29;
pub const POI_HOURS_DAYS: usize = 7;
pub const POI_HOURS_SLOTS_PER_DAY: usize = 2;
pub const POI_HOURS_FLAG_SEASONAL: u8 = 0x01;
pub const POI_HOURS_FLAG_TRUNCATED: u8 = 0x02;
pub const POI_CHUNK_SIZE: usize = 512;
pub const POI_CAT_ENTRY_LEN: usize = 13;
pub const POI_DIR_POOL_FIELDS_LEN: usize = 6;

/// The place categories. Discriminants are stable wire ids: a stored route names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PoiCategory {
    Water = 1,
    Campsite = 2,
    Accommodation = 3,
    Resupply = 4,
    Pharmacy = 5,
    BikeShop = 6,
    Peak = 7,
    Train = 8,
    Food = 10,
    CableCar = 11,
    Pass = 12,
    Shelter = 13,
    Toilets = 14,
    Rest = 15,
    Viewpoint = 16,
}

impl PoiCategory {
    /// Every category, in the order that the web planner and the device show.
    pub const ALL: [PoiCategory; POI_CATEGORY_COUNT as usize] = [
        PoiCategory::Water,
        PoiCategory::Resupply,
        PoiCategory::Food,
        PoiCategory::Campsite,
        PoiCategory::Accommodation,
        PoiCategory::BikeShop,
        PoiCategory::Train,
        PoiCategory::CableCar,
        PoiCategory::Peak,
        PoiCategory::Pass,
        PoiCategory::Shelter,
        PoiCategory::Toilets,
        PoiCategory::Pharmacy,
        PoiCategory::Rest,
        PoiCategory::Viewpoint,
    ];

    #[inline]
    pub const fn id(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_id(id: u8) -> Option<PoiCategory> {
        let mut i = 0;
        while i < Self::ALL.len() {
            if Self::ALL[i].id() == id {
                return Some(Self::ALL[i]);
            }
            i += 1;
        }
        None
    }

    /// The English name, as the web planner shows it.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            PoiCategory::Water => "Water",
            PoiCategory::Resupply => "Groceries",
            PoiCategory::Food => "Cafés & restaurants",
            PoiCategory::Campsite => "Campsites",
            PoiCategory::Accommodation => "Hotels & huts",
            PoiCategory::BikeShop => "Bike repair",
            PoiCategory::Train => "Trains & ferries",
            PoiCategory::CableCar => "Cable cars",
            PoiCategory::Peak => "Peaks",
            PoiCategory::Pass => "Passes",
            PoiCategory::Shelter => "Shelters",
            PoiCategory::Toilets => "Toilets & showers",
            PoiCategory::Pharmacy => "Pharmacies",
            PoiCategory::Rest => "Rest stops",
            PoiCategory::Viewpoint => "Viewpoints",
        }
    }
}

/// A settlement class, ordered from the largest to the smallest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SettlementClass {
    City = 0,
    Town = 1,
    Village = 2,
    Hamlet = 3,
}

impl SettlementClass {
    #[inline]
    pub const fn subtype_id(self) -> u8 {
        match self {
            SettlementClass::City => SETTLEMENT_SUBTYPE_CITY,
            SettlementClass::Town => SETTLEMENT_SUBTYPE_TOWN,
            SettlementClass::Village => SETTLEMENT_SUBTYPE_VILLAGE,
            SettlementClass::Hamlet => SETTLEMENT_SUBTYPE_HAMLET,
        }
    }

    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            SettlementClass::City => "City",
            SettlementClass::Town => "Town",
            SettlementClass::Village => "Village",
            SettlementClass::Hamlet => "Hamlet",
        }
    }
}

/// The settlement class of a subtype id, or `None` when the subtype is not a settlement.
#[inline]
pub const fn settlement_class_of(subtype_id: u8) -> Option<SettlementClass> {
    Some(match subtype_id {
        SETTLEMENT_SUBTYPE_CITY => SettlementClass::City,
        SETTLEMENT_SUBTYPE_TOWN => SettlementClass::Town,
        SETTLEMENT_SUBTYPE_VILLAGE => SettlementClass::Village,
        SETTLEMENT_SUBTYPE_HAMLET => SettlementClass::Hamlet,
        _ => return None,
    })
}

/// One subtype: a place kind of `planner/search/place-kinds.json`.
#[derive(Debug, Clone, Copy)]
pub struct PoiSubtype {
    pub category: PoiCategory,
    pub kind: &'static str,
    pub label: &'static str,
}

const fn subtype(category: PoiCategory, kind: &'static str, label: &'static str) -> PoiSubtype {
    PoiSubtype { category, kind, label }
}

/// Canonical subtype table, indexed by `subtype_id - 1`, in the order of the shared file.
pub const POI_SUBTYPES: [PoiSubtype; 39] = [
    subtype(PoiCategory::Water, "drinking_water", "Drinking water"),
    subtype(PoiCategory::Water, "water_tap", "Water tap"),
    subtype(PoiCategory::Water, "water_point", "Water point"),
    subtype(PoiCategory::Water, "spring", "Spring"),
    subtype(PoiCategory::Water, "fountain", "Fountain"),
    subtype(PoiCategory::Resupply, "supermarket", "Supermarket"),
    subtype(PoiCategory::Resupply, "convenience", "Convenience shop"),
    subtype(PoiCategory::Resupply, "greengrocer", "Greengrocer"),
    subtype(PoiCategory::Resupply, "butcher", "Butcher"),
    subtype(PoiCategory::Resupply, "deli", "Deli"),
    subtype(PoiCategory::Resupply, "marketplace", "Market"),
    subtype(PoiCategory::Resupply, "fuel", "Petrol station"),
    subtype(PoiCategory::Food, "restaurant", "Restaurant"),
    subtype(PoiCategory::Food, "cafe", "Café"),
    subtype(PoiCategory::Food, "fast_food", "Fast food"),
    subtype(PoiCategory::Food, "pub", "Pub"),
    subtype(PoiCategory::Food, "biergarten", "Beer garden"),
    subtype(PoiCategory::Food, "ice_cream", "Ice cream"),
    subtype(PoiCategory::Food, "bakery", "Bakery"),
    subtype(PoiCategory::Food, "pastry", "Pastry shop"),
    subtype(PoiCategory::Campsite, "campsite", "Campsite"),
    subtype(PoiCategory::Accommodation, "hotel", "Hotel"),
    subtype(PoiCategory::Accommodation, "hostel", "Hostel"),
    subtype(PoiCategory::Accommodation, "guest_house", "Guest house"),
    subtype(PoiCategory::Accommodation, "motel", "Motel"),
    subtype(PoiCategory::Accommodation, "hut", "Hut"),
    subtype(PoiCategory::BikeShop, "bike_shop", "Bike shop"),
    subtype(PoiCategory::BikeShop, "repair_station", "Repair station"),
    subtype(PoiCategory::Train, "train_station", "Station"),
    subtype(PoiCategory::Train, "ferry", "Ferry"),
    subtype(PoiCategory::CableCar, "cable_car_station", "Cable car station"),
    subtype(PoiCategory::Peak, "summit", "Peak"),
    subtype(PoiCategory::Pass, "pass", "Pass"),
    subtype(PoiCategory::Shelter, "shelter", "Shelter"),
    subtype(PoiCategory::Toilets, "toilets", "Toilets"),
    subtype(PoiCategory::Toilets, "shower", "Shower"),
    subtype(PoiCategory::Pharmacy, "pharmacy", "Pharmacy"),
    subtype(PoiCategory::Rest, "picnic_site", "Picnic site"),
    subtype(PoiCategory::Viewpoint, "viewpoint", "Viewpoint"),
];

/// The subtype id of a place kind. A kind that no place category holds stops the build of a constant.
pub const fn subtype_of_kind(kind: &str) -> u8 {
    match poi_subtype_id(kind) {
        Some(id) => id,
        None => panic!("no place category holds this kind"),
    }
}

/// The subtype id of a place kind, or `None` when no place category holds the kind.
pub const fn poi_subtype_id(kind: &str) -> Option<u8> {
    let mut i = 0;
    while i < POI_SUBTYPES.len() {
        if same(POI_SUBTYPES[i].kind.as_bytes(), kind.as_bytes()) {
            return Some(i as u8 + 1);
        }
        i += 1;
    }
    None
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    let mut i = 0;
    while i < a.len() && i < b.len() && a[i] == b[i] {
        i += 1;
    }
    i == a.len() && i == b.len()
}

#[inline]
pub fn poi_subtype_row(subtype_id: u8) -> Option<&'static PoiSubtype> {
    POI_SUBTYPES.get((subtype_id as usize).checked_sub(1)?)
}

/// Whether the record payload of this subtype is an hours reference. A summit holds an elevation
/// there and a settlement a population.
#[inline]
pub const fn poi_has_hours(subtype_id: u8) -> bool {
    subtype_id != SUMMIT_SUBTYPE_ID && settlement_class_of(subtype_id).is_none()
}

#[inline]
pub fn poi_category_of(subtype_id: u8) -> Option<PoiCategory> {
    poi_subtype_row(subtype_id).map(|row| row.category)
}

/// Directory category for a place or settlement record.
#[inline]
pub fn poi_directory_category_of(subtype_id: u8) -> Option<u8> {
    if settlement_class_of(subtype_id).is_some() {
        Some(SETTLEMENT_CATEGORY_ID)
    } else {
        poi_category_of(subtype_id).map(PoiCategory::id)
    }
}

#[inline]
pub fn poi_label_of(subtype_id: u8) -> Option<&'static str> {
    match settlement_class_of(subtype_id) {
        Some(class) => Some(class.name()),
        None => poi_subtype_row(subtype_id).map(|row| row.label),
    }
}

const _: () = assert!(POI_HOURS_BLOB_LEN == 1 + POI_HOURS_DAYS * POI_HOURS_SLOTS_PER_DAY * 2);
