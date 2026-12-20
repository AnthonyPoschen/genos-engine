//! Wheel power and longitudinal resistance in still air.

#[derive(Clone, Copy, Debug)]
pub struct RoadPower {
    /// Available at the wheels after driveline losses.
    pub wheel_power_w: f32,
    /// Frontal area multiplied by drag coefficient.
    pub drag_area_m2: f32,
}

impl RoadPower {
    /// Limit full-throttle torque by P = torque × angular speed. The
    /// transmission's torque limit remains authoritative at launch.
    #[must_use]
    pub fn torque(self, torque_nm: f32, speed_mps: f32, radius_m: f32) -> f32 {
        let speed = speed_mps.abs();
        if speed > 0. {
            torque_nm.min(self.wheel_power_w * radius_m / speed)
        } else {
            torque_nm
        }
    }

    /// Signed resistance, subtracted from forward force.
    #[must_use]
    pub fn drag_n(self, speed_mps: f32) -> f32 {
        const AIR_KG_M3: f32 = 1.225;
        0.5 * AIR_KG_M3 * self.drag_area_m2 * speed_mps.abs() * speed_mps
    }
}
