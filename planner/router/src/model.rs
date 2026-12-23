use crate::geometry::METRES_PER_UDEG;
use serde::{Deserialize, Serialize};

pub type Cost = u64;
pub const BIKE: u8 = 1;
pub const FOOT: u8 = 2;
pub const PUSH: u8 = 4;
pub const NO_ELEVATION: f32 = f32::MIN;

/// The height of a whole number of decimetres. The heights of the bake and of the routing package
/// are on this grid, so the stored costs of a road and its curve agree.
pub fn height(decimetres: i32) -> f32 {
    (f64::from(decimetres) / 10.0) as f32
}

/// The decimetres of the grid height that is nearest to `metres`.
pub fn decimetres(metres: f64) -> i32 {
    (metres * 10.0).round() as i32
}

/// `#[repr(C)]`: the routing bake stores points as 12-byte records.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub lat: i32,
    pub lon: i32,
    pub elevation: f32,
}

impl Point {
    pub fn distance(self, other: Self) -> f64 {
        let y = (other.lat as f64 - self.lat as f64) * METRES_PER_UDEG;
        let x = (other.lon as f64 - self.lon as f64)
            * METRES_PER_UDEG
            * ((self.lat as f64 + other.lat as f64) * 0.5e-6).to_radians().cos();
        x.hypot(y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Surface {
    #[default]
    Unknown,
    Paved,
    Compacted,
    Gravel,
    Dirt,
    Rough,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Road {
    pub from: u32,
    pub to: u32,
    pub way: i64,
    pub reversed: bool,
    pub length_m: u32,
    pub ascent_m: u32,
    pub descent_m: u32,
    pub surface: Surface,
    /// 0: cycleway, 1: quiet road, 2: main road, 3: track, 4: path, 5: steps, 6: ferry.
    pub class: u8,
    pub access: u8,
    /// MTB scale; 255 means that the source has no classification.
    pub difficulty: u8,
    pub hiking_difficulty: Option<u8>,
    /// A bridge or tunnel uses endpoint-interpolated elevation.
    pub structure: bool,
    pub shape: Vec<Point>,
}

impl Road {
    pub fn mtb_scale(&self) -> Option<u8> {
        (self.difficulty != 255).then_some(self.difficulty)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub weighting: Weighting,
    pub walking: bool,
    /// Moving time follows the mountain-bike pace curve.
    pub mtb_pace: bool,
    /// The share of the class preference of a road that each level of a signed cycle route takes
    /// away, on a road the rider cycles. 1 takes it away at every level.
    pub route_bonus: f64,
    /// The highest SAC grade on foot, or MTB grade by bike.
    pub max_difficulty: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Weighting {
    RoadBike(RoadBike),
    Weighted { surface: [f64; 6], road: [f64; 7], climb: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoadBike {
    Balanced,
    LessClimbing,
}

impl Profile {
    pub fn presets() -> Vec<Self> {
        let mut profiles = vec![
            Self {
                name: "touring".into(),
                walking: false,
                weighting: Weighting::Weighted {
                    surface: [1.4, 1.0, 1.15, 1.6, 2.5, 5.0],
                    road: [1.0, 1.5, 3.0, 1.2, 2.0, 8.0, 2.0],
                    climb: 10.0,
                },
                mtb_pace: false,
                route_bonus: 1.0,
                max_difficulty: 1,
            },
            Self {
                name: "gravel".into(),
                walking: false,
                weighting: Weighting::Weighted {
                    surface: [1.3, 1.6, 1.0, 1.0, 1.5, 4.0],
                    road: [1.1, 1.2, 4.0, 1.0, 2.0, 8.0, 2.0],
                    climb: 6.0,
                },
                mtb_pace: false,
                route_bonus: 0.125,
                max_difficulty: 1,
            },
            Self {
                name: "road".into(),
                walking: false,
                weighting: Weighting::RoadBike(RoadBike::Balanced),
                mtb_pace: false,
                route_bonus: 0.04,
                max_difficulty: 0,
            },
            Self {
                name: "hiking".into(),
                walking: true,
                weighting: Weighting::Weighted {
                    surface: [1.2, 1.3, 1.1, 1.0, 1.0, 1.1],
                    road: [1.4, 2.0, 8.0, 1.1, 1.0, 1.2, 2.0],
                    climb: 4.0,
                },
                mtb_pace: false,
                route_bonus: 0.0,
                // Up to `mountain_hiking` (T2); `hiking/alpine` goes to T6.
                max_difficulty: 2,
            },
        ];
        let mut mtb = profiles[1].clone();
        mtb.name = "mtb".into();
        mtb.weighting = Weighting::Weighted {
            surface: [1.4, 1.3, 1.1, 1.0, 1.0, 1.8],
            road: [1.2, 1.4, 4.0, 1.0, 1.0, 8.0, 2.0],
            climb: 6.0,
        };
        mtb.route_bonus = 0.04;
        mtb.max_difficulty = 2;
        mtb.mtb_pace = true;
        profiles.push(mtb);
        let variants: Vec<_> = profiles
            .iter()
            .filter(|profile| ["touring", "gravel", "road"].contains(&profile.name.as_str()))
            .map(|profile| {
                let mut p = profile.clone();
                p.name = format!("{}/less-climbing", profile.name);
                match &mut p.weighting {
                    Weighting::RoadBike(road) => *road = RoadBike::LessClimbing,
                    Weighting::Weighted { climb, .. } => *climb *= 8.0,
                }
                p
            })
            .collect();
        profiles.extend(variants);
        // A detour for gravel. Trails get dearer with asphalt, so the farm and forest roads win and not
        // the footpaths.
        let mut more = profiles.iter().find(|p| p.name == "gravel").unwrap().clone();
        more.name = "gravel/more-gravel".into();
        more.weighting = Weighting::Weighted {
            surface: [1.3, 2.8, 1.0, 1.0, 1.5, 5.0],
            road: [1.1, 1.2, 4.0, 1.0, 3.5, 8.0, 2.0],
            climb: 6.0,
        };
        profiles.push(more);
        // Explicit skill choices up to the highest known grade, so an unknown grade value (255)
        // stays refused. Alpine keeps off T5 and T6 paths only through their cost factors.
        for (base, name, difficulty) in [("mtb", "mtb/technical", 6), ("hiking", "hiking/alpine", 6)] {
            let mut profile = profiles.iter().find(|p| p.name == base).unwrap().clone();
            profile.name = name.into();
            profile.max_difficulty = difficulty;
            profiles.push(profile);
        }
        profiles
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Weighting::Weighted { surface, road, climb } = &self.weighting {
            if surface.iter().chain(road).any(|v| !v.is_finite() || *v < 0.01 || *v > 1000.0)
                || !climb.is_finite()
                || !(0.0..=1000.0).contains(climb)
            {
                return Err("Weights must be finite, positive and at most 1000; climb may be zero".into());
            }
        }
        if !(0.0..=1.0).contains(&self.route_bonus) {
            return Err("A route bonus is a share from 0 to 1 per route level".into());
        }
        Ok(())
    }

    pub fn permits(&self, road: &Road) -> bool {
        let too_difficult = if self.walking {
            road.hiking_difficulty.is_some_and(|d| d > self.max_difficulty)
        } else {
            road.mtb_scale().is_some_and(|d| d > self.max_difficulty) || road.hiking_difficulty.is_some_and(|d| d > 2)
        };
        // Cycling profiles never carry a bike up steps.
        road.access & self.modes() != 0 && !too_difficult && (self.walking || road.class != 5)
    }

    /// The modes the profile moves in: on foot, or cycling and pushing.
    pub fn modes(&self) -> u8 {
        if self.walking {
            FOOT
        } else {
            BIKE | PUSH
        }
    }

    /// The mode the rider uses on a permitted road: a cyclist pushes where riding is not allowed.
    pub fn mode(&self, road: &Road) -> u8 {
        if self.walking {
            FOOT
        } else if road.access & BIKE != 0 {
            BIKE
        } else {
            PUSH
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pace {
    pub cycling_kmh: f64,
    pub walking_kmh: f64,
    /// A larger value means more time. This never enters the route cost.
    pub personal_multiplier: f64,
}

impl Default for Pace {
    fn default() -> Self {
        Self { cycling_kmh: 19.0, walking_kmh: 4.5, personal_multiplier: 1.0 }
    }
}

impl Pace {
    pub fn validate(&self) -> Result<(), String> {
        if !(1.0..=80.0).contains(&self.cycling_kmh)
            || !(0.5..=15.0).contains(&self.walking_kmh)
            || !(0.25..=4.0).contains(&self.personal_multiplier)
        {
            return Err("Pace requires cycling 1–80 km/h, walking 0.5–15 km/h and multiplier 0.25–4".into());
        }
        Ok(())
    }

    pub fn segment_seconds(&self, from: Point, to: Point, walk: bool, mtb: bool) -> f64 {
        let rise = if from.elevation == NO_ELEVATION || to.elevation == NO_ELEVATION {
            0.0
        } else {
            to.elevation as f64 - from.elevation as f64
        };
        self.seconds(from.distance(to), rise, walk, mtb)
    }

    /// The moving time over `distance_m` that rises by `rise_m`, a drop when negative.
    pub fn seconds(&self, distance_m: f64, rise_m: f64, walk: bool, mtb: bool) -> f64 {
        let gradient = rise_m / distance_m.max(1.0);
        let minutes_per_km = if walk {
            60.0 / self.walking_kmh * (3.5 * ((gradient.clamp(-0.5, 0.5) + 0.05).abs() - 0.05)).exp()
        } else {
            60.0 / self.cycling_kmh * cycling_pace(gradient, mtb) / cycling_pace(0.0, false)
        };
        distance_m / 1000.0 * minutes_per_km * 60.0 * self.personal_multiplier
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Totals {
    pub distance_m: u64,
    pub ascent_m: u64,
    pub descent_m: u64,
    pub seconds: f64,
    pub surface_m: [u64; 6],
    pub unknown_elevation_m: u64,
    pub pushing_m: u64,
}

impl Totals {
    pub fn add(&mut self, other: &Self) {
        self.distance_m += other.distance_m;
        self.ascent_m += other.ascent_m;
        self.descent_m += other.descent_m;
        self.seconds += other.seconds;
        for (metres, other) in self.surface_m.iter_mut().zip(other.surface_m) {
            *metres += other;
        }
        self.unknown_elevation_m += other.unknown_elevation_m;
        self.pushing_m += other.pushing_m;
    }
}

// Frozen log-pace curve and broad bike offsets from the ride-time model. Learning stays with the host.
fn cycling_pace(gradient: f64, mtb: bool) -> f64 {
    const GRADES: [f64; 9] = [-0.2, -0.1, -0.05, -0.02, 0.0, 0.02, 0.05, 0.1, 0.2];
    const PACE: [f64; 9] = [
        3.6678441275,
        2.4586028318,
        1.8631026063,
        2.0623855840,
        2.3229872458,
        2.7963045324,
        3.8723657434,
        5.7198863509,
        8.7498015838,
    ];
    let grade = gradient.clamp(GRADES[0], GRADES[8]);
    let right = GRADES.partition_point(|&g| g < grade).clamp(1, 8);
    let t = (grade - GRADES[right - 1]) / (GRADES[right] - GRADES[right - 1]);
    (PACE[right - 1].ln() * (1.0 - t) + PACE[right].ln() * t + if mtb { 0.2243923187 } else { 0.0268886981 }).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_choices_set_difficulty_limits_and_bicycles_avoid_steps() {
        let path = Road {
            from: 0,
            to: 1,
            way: 1,
            reversed: false,
            length_m: 100,
            ascent_m: 0,
            descent_m: 0,
            surface: Surface::Dirt,
            class: 4,
            access: BIKE | FOOT | PUSH,
            difficulty: 255,
            hiking_difficulty: None,
            structure: false,
            shape: vec![],
        };
        for profile in Profile::presets() {
            profile.validate().unwrap();
            assert_eq!(profile.permits(&Road { class: 5, ..path.clone() }), profile.walking, "{}", profile.name);
            let sac = (1..=6).filter(|&t| profile.permits(&Road { hiking_difficulty: Some(t), ..path.clone() }));
            let mtb = (0..=6).filter(|&s| profile.permits(&Road { difficulty: s, ..path.clone() }));
            let expected = match profile.name.as_str() {
                "hiking/alpine" => (6, 6),
                "mtb/technical" => (2, 6),
                name if name.starts_with("hiking") => (2, 6),
                name if name.starts_with("mtb") => (2, 2),
                name if name.starts_with("road") => (2, 0),
                _ => (2, 1),
            };
            assert_eq!((sac.max().unwrap(), mtb.max().unwrap()), expected, "{}", profile.name);
        }
    }
}
