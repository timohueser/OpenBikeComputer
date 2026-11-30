pub const POI_CATEGORY_COUNT: u8 = 10;
/// Geographic landmarks share the POI spatial index, outside the service categories.
pub const SUMMIT_CATEGORY_ID: u8 = 7;
pub const SUMMIT_SUBTYPE_ID: u8 = 19;
pub const TRAIN_CATEGORY_ID: u8 = 8;
pub const TRAIN_SUBTYPE_ID: u8 = 20;
pub const SUMMIT_ELEVATION_UNKNOWN: i16 = i16::MIN;
/// Settlement names share the POI spatial index, outside the service categories.
pub const SETTLEMENT_CATEGORY_ID: u8 = 9;
pub const SETTLEMENT_SUBTYPE_CITY: u8 = 21;
pub const SETTLEMENT_SUBTYPE_TOWN: u8 = 22;
pub const SETTLEMENT_SUBTYPE_VILLAGE: u8 = 23;
pub const SETTLEMENT_SUBTYPE_HAMLET: u8 = 24;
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

/// Fixed metadata shared by service and landmark records. Identity is scoped to the map revision.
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
            if !(-90_000_000..=90_000_000).contains(&lat) || !(-180_000_000..=180_000_000).contains(&lon) {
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

/// The browsable POI categories. Discriminants are stable wire ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PoiCategory {
    Water = 1,
    Campsite = 2,
    Accommodation = 3,
    Resupply = 4,
    Pharmacy = 5,
    BikeShop = 6,
    Train = TRAIN_CATEGORY_ID,
    Restaurant = 10,
    Cafe = 11,
    Fuel = 12,
}

impl PoiCategory {
    pub const ALL: [PoiCategory; POI_CATEGORY_COUNT as usize] = [
        PoiCategory::Water,
        PoiCategory::Campsite,
        PoiCategory::Accommodation,
        PoiCategory::Resupply,
        PoiCategory::Pharmacy,
        PoiCategory::BikeShop,
        PoiCategory::Train,
        PoiCategory::Restaurant,
        PoiCategory::Cafe,
        PoiCategory::Fuel,
    ];

    #[inline]
    pub const fn id(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_id(id: u8) -> Option<PoiCategory> {
        Some(match id {
            1 => PoiCategory::Water,
            2 => PoiCategory::Campsite,
            3 => PoiCategory::Accommodation,
            4 => PoiCategory::Resupply,
            5 => PoiCategory::Pharmacy,
            6 => PoiCategory::BikeShop,
            TRAIN_CATEGORY_ID => PoiCategory::Train,
            10 => PoiCategory::Restaurant,
            11 => PoiCategory::Cafe,
            12 => PoiCategory::Fuel,
            _ => return None,
        })
    }

    /// Stable device-facing category label, distinct from a subtype fallback label.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            PoiCategory::Water => "Water",
            PoiCategory::Campsite => "Campsite",
            PoiCategory::Accommodation => "Lodging",
            PoiCategory::Resupply => "Resupply",
            PoiCategory::Pharmacy => "Pharmacy",
            PoiCategory::BikeShop => "Bike shop",
            PoiCategory::Train => "Train station",
            PoiCategory::Restaurant => "Restaurant",
            PoiCategory::Cafe => "Cafe",
            PoiCategory::Fuel => "Fuel station",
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
    pub const ALL: [SettlementClass; 4] =
        [SettlementClass::City, SettlementClass::Town, SettlementClass::Village, SettlementClass::Hamlet];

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

/// One append-only subtype row.
#[derive(Debug, Clone, Copy)]
pub struct PoiSubtype {
    pub category: PoiCategory,
    pub label: &'static str,
}

const fn subtype(category: PoiCategory, label: &'static str) -> PoiSubtype {
    PoiSubtype { category, label }
}

/// Canonical subtype table, indexed by `subtype_id - 1`.
pub const POI_SUBTYPES: [PoiSubtype; 18] = [
    subtype(PoiCategory::Water, "Drinking water"),
    subtype(PoiCategory::Water, "Spring"),
    subtype(PoiCategory::Water, "Water tap"),
    subtype(PoiCategory::Water, "Water point"),
    subtype(PoiCategory::Campsite, "Campsite"),
    subtype(PoiCategory::Campsite, "Caravan site"),
    subtype(PoiCategory::Accommodation, "Hotel"),
    subtype(PoiCategory::Accommodation, "Hostel"),
    subtype(PoiCategory::Accommodation, "Guest house"),
    subtype(PoiCategory::Accommodation, "Motel"),
    subtype(PoiCategory::Accommodation, "Wilderness hut"),
    subtype(PoiCategory::Accommodation, "Alpine hut"),
    subtype(PoiCategory::Resupply, "Supermarket"),
    subtype(PoiCategory::Resupply, "Convenience"),
    subtype(PoiCategory::Resupply, "Bakery"),
    subtype(PoiCategory::Resupply, "Marketplace"),
    subtype(PoiCategory::Pharmacy, "Pharmacy"),
    subtype(PoiCategory::BikeShop, "Bike shop"),
];

pub const RESTAURANT_SUBTYPE_ID: u8 = 25;
pub const CAFE_SUBTYPE_ID: u8 = 26;
pub const FUEL_SUBTYPE_ID: u8 = 27;
const RESTAURANT_SUBTYPE: PoiSubtype = subtype(PoiCategory::Restaurant, "Restaurant");
const CAFE_SUBTYPE: PoiSubtype = subtype(PoiCategory::Cafe, "Cafe");
const FUEL_SUBTYPE: PoiSubtype = subtype(PoiCategory::Fuel, "Fuel station");
const TRAIN_SUBTYPE: PoiSubtype = subtype(PoiCategory::Train, "Train station");

#[inline]
pub fn poi_subtype_row(subtype_id: u8) -> Option<&'static PoiSubtype> {
    if subtype_id == TRAIN_SUBTYPE_ID {
        return Some(&TRAIN_SUBTYPE);
    }
    match subtype_id {
        RESTAURANT_SUBTYPE_ID => return Some(&RESTAURANT_SUBTYPE),
        CAFE_SUBTYPE_ID => return Some(&CAFE_SUBTYPE),
        FUEL_SUBTYPE_ID => return Some(&FUEL_SUBTYPE),
        _ => {}
    }
    if subtype_id == 0 {
        return None;
    }
    POI_SUBTYPES.get(subtype_id as usize - 1)
}

#[inline]
pub fn poi_category_of(subtype_id: u8) -> Option<PoiCategory> {
    poi_subtype_row(subtype_id).map(|row| row.category)
}

/// Directory category for a service, geographic landmark or settlement record.
#[inline]
pub fn poi_directory_category_of(subtype_id: u8) -> Option<u8> {
    if subtype_id == SUMMIT_SUBTYPE_ID {
        Some(SUMMIT_CATEGORY_ID)
    } else if settlement_class_of(subtype_id).is_some() {
        Some(SETTLEMENT_CATEGORY_ID)
    } else {
        poi_category_of(subtype_id).map(PoiCategory::id)
    }
}

#[inline]
pub fn poi_label_of(subtype_id: u8) -> Option<&'static str> {
    if subtype_id == SUMMIT_SUBTYPE_ID {
        Some("Summit")
    } else if let Some(class) = settlement_class_of(subtype_id) {
        Some(class.name())
    } else {
        poi_subtype_row(subtype_id).map(|row| row.label)
    }
}

const _: () = assert!(SETTLEMENT_CATEGORY_ID > TRAIN_CATEGORY_ID);
const _: () = assert!(SETTLEMENT_SUBTYPE_CITY > TRAIN_SUBTYPE_ID);
const _: () = assert!(POI_HOURS_BLOB_LEN == 1 + POI_HOURS_DAYS * POI_HOURS_SLOTS_PER_DAY * 2);
