//! Local equirectangular distances for (longitude, latitude) in integer microdegrees.

/// Meters of ground per degree in the shared local-equirectangular Earth model.
pub const M_PER_DEG: f64 = 111_320.0;
/// Metres of latitude per integer coordinate unit.
pub const M_PER_UDEG: f64 = M_PER_DEG / 1_000_000.0;

#[inline]
pub fn cos_lat(lat_ud: i32) -> f32 {
    libm::cosf((lat_ud as f32 / 1e6).to_radians())
}

/// The differences wrap. Two positions on the globe are never further apart than an `i32` holds;
/// a file may hold any position, and for those the result is a wrong number, never a panic.
#[inline]
pub fn delta_m(from: (i32, i32), to: (i32, i32), cl: f32) -> (f32, f32) {
    let dlon = to.0.wrapping_sub(from.0) as f32 * 1e-6;
    let dlat = to.1.wrapping_sub(from.1) as f32 * 1e-6;
    (dlon * M_PER_DEG as f32 * cl, dlat * M_PER_DEG as f32)
}

#[inline]
pub fn ground_dist_m_cl(a: (i32, i32), b: (i32, i32), cl: f32) -> f32 {
    let (mx, my) = delta_m(a, b, cl);
    libm::sqrtf(mx * mx + my * my)
}

#[inline]
pub fn ground_dist_m(a: (i32, i32), b: (i32, i32)) -> f32 {
    ground_dist_m_cl(a, b, cos_lat(a.1))
}

/// Whether longitude and latitude lie within the inclusive geographic bounds.
pub fn valid_position(lon: i32, lat: i32) -> bool {
    (-180_000_000..=180_000_000).contains(&lon) && (-90_000_000..=90_000_000).contains(&lat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_distance_between_positions_off_the_globe_is_a_number() {
        let far = ground_dist_m((i32::MIN, i32::MIN), (i32::MAX, i32::MAX));
        assert!(far.is_finite());
        // The widest pair the globe holds is exact.
        let (mx, my) = delta_m((-180_000_000, -90_000_000), (180_000_000, 90_000_000), 1.0);
        assert_eq!((mx, my), (360.0 * M_PER_DEG as f32, 180.0 * M_PER_DEG as f32));
    }

    #[test]
    fn position_bounds_include_the_poles_and_antimeridian() {
        for sign in [-1, 1] {
            assert!(valid_position(sign * 180_000_000, sign * 90_000_000));
            assert!(!valid_position(sign * 180_000_001, 0));
            assert!(!valid_position(0, sign * 90_000_001));
        }
    }
}
