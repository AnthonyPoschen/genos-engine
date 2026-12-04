//! The sun clock: where the sun stands for a latitude, a day of the year and
//! a time of day.
//!
//! This is a scene-layer model and not a lighting setting. The lighting
//! settings keep `time_of_day` for the ambient curve and the sky scale; the
//! editor reads that clock, this model, and writes the sun's azimuth and
//! elevation. Azimuth 0 is toward -Z (north), growing toward +X (east).

/// What places the sun in the sky besides the time of day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunClock {
    /// Degrees north of the equator, -90 to 90.
    pub latitude: f32,
    /// Day of the year, 1 to 366. Day 80 is near the March equinox.
    pub day_of_year: f32,
    /// True while the sun's angles come from the clock. A direct edit of
    /// azimuth or elevation detaches the sun; a time-of-day edit attaches it.
    pub follow: bool,
}

impl Default for SunClock {
    fn default() -> Self {
        Self { latitude: -33.9, day_of_year: 80.0, follow: false }
    }
}

/// The tilt of the earth's axis, in degrees.
const TILT: f32 = 23.44;

/// Azimuth and elevation of the sun, in degrees, at `hours` (0 to 24, solar
/// time: 12 is noon) on `day_of_year` at `latitude`. Azimuth is from north,
/// clockwise, with north as -Z.
#[must_use]
pub fn solar_angles(latitude: f32, day_of_year: f32, hours: f32) -> (f32, f32) {
    let declination = (TILT * (std::f32::consts::TAU * (284.0 + day_of_year) / 365.0).sin()).to_radians();
    let hour_angle = (15.0 * (hours - 12.0)).to_radians();
    let lat = latitude.clamp(-90.0, 90.0).to_radians();
    let sin_el = lat.sin() * declination.sin() + lat.cos() * declination.cos() * hour_angle.cos();
    let elevation = sin_el.clamp(-1.0, 1.0).asin();
    // From the south, positive toward the west; turned to north-based below.
    let from_south = hour_angle.sin().atan2(hour_angle.cos() * lat.sin() - declination.tan() * lat.cos());
    let azimuth = (from_south.to_degrees() + 180.0).rem_euclid(360.0);
    (azimuth, elevation.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_at_the_equinox_on_the_equator_is_overhead() {
        let (_, el) = solar_angles(0.0, 80.0, 12.0);
        assert!(el > 88.0, "{el}");
    }

    #[test]
    fn in_the_south_the_noon_sun_is_north_and_in_the_north_it_is_south() {
        let (az, el) = solar_angles(-33.9, 80.0, 12.0);
        assert!(az < 1.0 || az > 359.0, "{az}");
        assert!((el - 56.0).abs() < 2.0, "{el}");
        let (az, _) = solar_angles(45.0, 80.0, 12.0);
        assert!((az - 180.0).abs() < 1.0, "{az}");
    }

    #[test]
    fn the_sun_rises_in_the_east_and_sets_in_the_west() {
        let (morning, _) = solar_angles(-33.9, 80.0, 8.0);
        let (evening, _) = solar_angles(-33.9, 80.0, 16.0);
        assert!(morning > 0.0 && morning < 180.0, "{morning}");
        assert!(evening > 180.0, "{evening}");
        let (_, midnight) = solar_angles(-33.9, 80.0, 0.0);
        assert!(midnight < 0.0, "{midnight}");
    }
}
