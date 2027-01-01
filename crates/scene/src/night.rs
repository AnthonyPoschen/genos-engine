//! Optional sky for clock-driven scenes. All directions are world-space.
//! The game supplies the phase in turns, from new (0) through full (0.5).
use crate::{solar_angles, sun_direction, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NightSky {
    pub moon: Vec3,
    pub illuminated: f32,
    /// Sine and cosine of latitude, then of the stellar rotation.
    pub rotation: [f32; 4],
}

impl NightSky {
    /// Use the fractional day of year for continuous stellar rotation.
    /// Circular orbit in the same plane as the apparent path of the sun.
    /// Positive elongation places a waxing moon east of the sun.
    #[must_use]
    pub fn at(latitude: f32, day: f32, hour: f32, phase: f32) -> Self {
        let phase = phase.rem_euclid(1.);
        let (az, el) = solar_angles(latitude, day + phase * 365., hour - phase * 24.);
        let moon = -sun_direction(az, el, 1.);
        let (az, el) = solar_angles(latitude, day, hour);
        let illuminated = (0.5 + 0.5 * moon.dot(sun_direction(az, el, 1.))).clamp(0., 1.);
        let (sl, cl) = latitude.to_radians().sin_cos();
        let turns = hour / 24. + (day - 1.) / 365.;
        let (s, c) = (std::f32::consts::TAU * turns).sin_cos();
        Self {
            moon,
            illuminated,
            rotation: [sl, cl, s, c],
        }
    }

    /// Scale the authored nighttime sky floor in scene-linear units.
    /// Keep twilight and daytime unchanged. Low moons contribute less.
    #[must_use]
    pub fn ambient_scale(self, sun_y: f32) -> f32 {
        let t = ((-sun_y - 0.06) / 0.16).clamp(0., 1.);
        let night = t * t * (3. - 2. * t);
        let moonlight = self.illuminated.powi(2) * self.moon.y.max(0.);
        1. + night * (0.35 + 2.65 * moonlight - 1.)
    }
}

#[test]
fn phase_and_altitude_control_the_night_floor() {
    let sky = |hour, phase| NightSky::at(0., 80., hour, phase);
    let full = sky(0., 0.5);
    let new = sky(0., 0.);
    let quarter = sky(20., 0.25);
    assert!(full.illuminated > 0.999 && full.moon.y > 0.99);
    assert!(new.illuminated < 0.001 && new.moon.y < 0.);
    assert!((quarter.illuminated - 0.5).abs() < 0.02 && quarter.moon.x < 0.);
    assert!(full.ambient_scale(-1.) > quarter.ambient_scale(-1.));
    assert!(quarter.ambient_scale(-1.) > new.ambient_scale(-1.));
    assert_eq!(sky(4., 0.25).ambient_scale(-1.), new.ambient_scale(-1.));
    assert_eq!(full.ambient_scale(0.), 1.);
    assert_eq!(new.ambient_scale(1.), 1.);
}
