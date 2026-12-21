use super::{
    bank::{Clip, Voices},
    Drive, EnginePhase,
};
use crate::{AudioError, GameAudio, Vec3};

const CATCH: f32 = 0.48;

#[derive(Default)]
pub(super) struct Diesel {
    age: f32,
    cranking: bool,
    previous: Option<Vec3>,
    pub rpm: f32,
    load: f32,
    pub airspeed: f32,
    pub wind_gain: f32,
    pub starts: u32,
}

fn pedal(car: Drive) -> f32 {
    car.throttle.abs().min(1.0)
}

fn target(car: Drive, idle_rpm: f32) -> f32 {
    // Continuous fallback until the drivetrain supplies the crank speed.
    let speed = (car.speed_mps.abs() / 34.0).min(1.0);
    car.rpm
        .unwrap_or_else(|| idle_rpm + 1900.0 * speed + (735.0 - 370.0 * speed) * pedal(car))
        .clamp(idle_rpm * 0.5, idle_rpm * 6.0)
}

impl Diesel {
    fn response_time(&self, car: Drive, desired: f32) -> f32 {
        if car.rpm.is_some() {
            0.055
        } else if desired > self.rpm {
            0.24
        } else {
            0.40
        }
    }

    fn stop(&mut self, audio: &GameAudio, voices: &mut Voices) -> Result<(), AudioError> {
        if let Some(p) = self.previous.take() {
            for clip in [Clip::Run, Clip::Start, Clip::Crank, Clip::Release] {
                voices.stop(clip);
            }
            if self.rpm > 0.0 {
                voices.trigger(audio, Clip::Stop, p, 0.88, 0.95)?;
            }
            voices.trigger(audio, Clip::Release, p, 0.36, 0.8)?;
        }
        self.cranking = false;
        self.age = 0.0;
        self.rpm = 0.0;
        self.load = 0.0;
        self.airspeed = 0.0;
        self.wind_gain = 0.0;
        Ok(())
    }

    fn crank(
        &mut self,
        audio: &GameAudio,
        voices: &mut Voices,
        p: Vec3,
        dt: f32,
    ) -> Result<(), AudioError> {
        const SWITCH: f32 = 0.2;
        if !self.cranking {
            self.cranking = true;
            self.age = 0.0;
            self.rpm = 0.0;
            self.load = 0.0;
            self.wind_gain = 0.0;
            self.starts += 1;
            voices.stop(Clip::Stop);
            voices.trigger(audio, Clip::Run, p, 0.70, 0.86)?;
        }
        let before = self.age;
        self.age += dt;
        if before < SWITCH && self.age >= SWITCH {
            voices.trigger(audio, Clip::Start, p, 0.65, 0.92)?;
        }
        if self.age >= SWITCH {
            let pitch = 0.72 + 0.18 * self.age.min(1.0);
            voices.sound(audio, Clip::Starter, Some(p), 0.85, pitch)?;
        }
        Ok(())
    }

    pub fn update(
        &mut self,
        audio: &GameAudio,
        voices: &mut Voices,
        drive: Option<Drive>,
        wait: f32,
        dt: f32,
    ) -> Result<(), AudioError> {
        let Some([idle_rpm, rev_rpm, load_rpm]) = voices.layout.rpm else {
            return Ok(());
        };
        let Some(car) = drive else {
            return self.stop(audio, voices);
        };
        let p = car.engine;
        let first = self.previous.replace(p).is_none();
        let fade = match car.phase {
            EnginePhase::Cranking => {
                return self.crank(audio, voices, p, dt);
            }
            EnginePhase::Running => {
                if self.cranking {
                    self.cranking = false;
                    voices.trigger(audio, Clip::Release, p, 0.40, 1.0)?;
                    self.rpm = idle_rpm + 70.0;
                } else if first {
                    voices.stop(Clip::Stop);
                    self.rpm = target(car, idle_rpm);
                }
                1.0
            }
            EnginePhase::Automatic => {
                let before = self.age;
                if first {
                    voices.stop(Clip::Stop);
                    if car.speed_mps.abs() > 1.0 || car.rpm.is_some() {
                        self.age = wait + CATCH + 4.0;
                        self.rpm = target(car, idle_rpm);
                        self.load = pedal(car);
                    } else {
                        voices.trigger(audio, Clip::Run, p, 0.70, 0.86)?;
                        self.starts += 1;
                    }
                } else {
                    self.age += dt;
                }
                if self.age < wait {
                    // A low electrical whir under the run detent, before cranking.
                    voices.sound(audio, Clip::Fan, Some(p), 0.052, 0.87)?;
                }
                if before < wait && self.age >= wait && self.rpm == 0.0 {
                    voices.trigger(audio, Clip::Start, p, 0.65, 0.92)?;
                    voices.trigger(audio, Clip::Crank, p, 0.96, 0.96)?;
                }
                let running = self.age - wait - CATCH;
                if running < 0.0 {
                    return Ok(());
                }
                if self.rpm == 0.0 {
                    voices.trigger(audio, Clip::Release, p, 0.40, 1.0)?;
                    self.rpm = idle_rpm + 70.0;
                }
                (running / 0.25).min(1.0)
            }
        };
        let desired = target(car, idle_rpm);
        let tau = self.response_time(car, desired);
        self.rpm += (desired - self.rpm) * (1.0 - (-dt / tau).exp());
        self.load += (pedal(car) - self.load) * (1.0 - (-dt / 0.12).exp());
        let [idle, rev, load] = weights(
            self.rpm,
            [idle_rpm, rev_rpm, load_rpm],
            voices.layout.correlation,
        );
        let gain = fade * (0.82 + 0.15 * self.load);
        voices.sound(audio, Clip::Idle, Some(p), gain * idle, self.rpm / idle_rpm)?;
        voices.sound(audio, Clip::Rev, Some(p), gain * rev, self.rpm / rev_rpm)?;
        voices.sound(
            audio,
            Clip::Load,
            Some(p),
            fade * (0.63 + 0.37 * self.load) * load,
            self.rpm / load_rpm,
        )?;

        let speed = (car.speed_mps.abs() / 24.0).min(1.0);
        self.airspeed = (car.speed_mps - car.wind.dot(car.forward.normalize())).max(0.0);
        let pressure = ((self.airspeed - 6.0) / 25.0).clamp(0.0, 1.0).powi(2);
        self.wind_gain = if car.cab { pressure * 0.64 } else { 0.0 };
        if car.cab {
            voices.sound(
                audio,
                Clip::Cab,
                None,
                0.54 * speed.sqrt(),
                0.76 + 0.35 * speed,
            )?;
            voices.sound(
                audio,
                Clip::Glass,
                None,
                self.wind_gain,
                0.80 + 0.30 * pressure,
            )?;
        }
        Ok(())
    }
}

// Adjacent loops share a strong firing pulse. Account for their measured
// correlation at matching RPM so the blend doesn't get louder in the middle.
fn weights(rpm: f32, [a, b, c]: [f32; 3], correlation: [f32; 2]) -> [f32; 3] {
    let pair = |a: f32, b: f32, correlation: f32| {
        let t = ((rpm - a) / (b - a)).clamp(0.0, 1.0);
        let high = t * t * (3.0 - 2.0 * t);
        let low = 1.0 - high;
        let rms = (low * low + high * high + 2.0 * correlation * low * high).sqrt();
        (low / rms, high / rms)
    };
    if rpm < b {
        let (idle, rev) = pair(a, b, correlation[0]);
        [idle, rev, 0.0]
    } else {
        let (rev, load) = pair(b, c, correlation[1]);
        [0.0, rev, load]
    }
}
