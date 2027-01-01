/// Raw steering and pedal targets for one frame. Sample the pedals per physics tick.
#[derive(Clone, Copy, Default)]
pub struct DriveInput {
    pub steer: f32,
    pub keyboard: [f32; 2],
    pub triggers: [f32; 2],
    pub enabled: bool,
}

/// Keyboard pedal positions belong to one driver. Drop them on dismount.
#[derive(Clone, Copy, Default)]
pub struct Pedals {
    gas: f32,
    brake: f32,
}

impl Pedals {
    pub const TRAVEL_SECONDS: f32 = 0.2;

    /// A keyboard pedal travels from rest to full pressure in 200 ms.
    /// Triggers already report physical travel.
    pub fn advance(&mut self, input: DriveInput, seconds: f32) -> (f32, f32) {
        let step = seconds.max(0.) / Self::TRAVEL_SECONDS;
        let approach = |from: f32, to: f32| {
            if (to - from).abs() <= step + 1e-6 {
                to
            } else {
                from + step.copysign(to - from)
            }
        };
        let [gas, brake] = input.keyboard;
        let [rt, lt] = input.triggers;
        self.brake = approach(self.brake, brake);
        let pressure = self.brake.max(lt);
        self.gas = if !input.enabled || pressure > 0. || rt != 0. {
            0.
        } else {
            approach(self.gas, gas)
        };
        let throttle = if !input.enabled || pressure > 0. {
            0.
        } else {
            self.gas + rt
        };
        (throttle, pressure)
    }
}
