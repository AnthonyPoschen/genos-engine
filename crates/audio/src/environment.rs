//! Optional recordings for a vehicle preview, a motorboat, shore and trees.
//! The simulation owns the inputs. The device and propagation workers own playback.

mod bank;
mod drive;
mod inputs;
mod live;
#[cfg(test)]
mod tests;
pub use inputs::{
    hull_surface, wall_surface, Canopy, Drive, EnginePhase, Environment, Motorboat, Shore,
};
pub use live::LiveAudio;

/// Project-owned bank, relative to the process working directory.
pub const DEFAULT_BANK: &str = "assets/audio.json";

use crate::{AudioError, DevicePath, GameAudio, SpatialFrame};
use bank::{Clip, Voices};
use drive::Diesel;

/// Values before propagation and the bucket and master controls.
#[derive(Default, Clone, Copy, Debug)]
pub struct Levels {
    pub rpm: f32,
    pub starts: u32,
    pub airspeed_mps: f32,
    pub wind: f32,
    pub leaves: f32,
    pub creaks: u32,
    pub waves: f32,
    pub river: f32,
    pub propeller: f32,
    pub wash: f32,
    pub power: f32,
}

/// A small resident library using the same game controls as any other caller.
pub struct Soundscape {
    audio: GameAudio,
    generation: Option<u64>,
    tick: u64,
    wait: f32,
    state: State,
}

#[derive(Default)]
struct State {
    voices: Voices,
    diesel: Diesel,
    levels: Levels,
    creak_delay: f32,
    stern_load: f32,
}

impl Soundscape {
    /// # Errors
    /// Reports unreadable recording data or a failed audio device.
    pub fn open(device: impl DevicePath + 'static, path: &std::path::Path) -> Result<Self, String> {
        bank::open(device, path)
            .map(Self::new)
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    fn new((audio, layout): (GameAudio, bank::Layout)) -> Self {
        Self {
            audio,
            generation: None,
            tick: 0,
            wait: 0.6,
            state: State::new(layout),
        }
    }

    /// Reference shaft speeds for the three running loops, when supplied.
    #[must_use]
    pub fn reference_rpm(&self) -> Option<[f32; 3]> {
        self.state.voices.layout.rpm
    }

    /// Time between the run and start detents for stationary starts.
    #[must_use]
    pub fn with_preheat(mut self, seconds: f32) -> Self {
        self.wait = seconds.max(0.05);
        self
    }

    #[must_use]
    pub fn audio(&self) -> &GameAudio {
        &self.audio
    }

    #[must_use]
    pub fn levels(&self) -> Levels {
        self.state.levels
    }

    /// Advance the source controls and submit one pose. A generation change
    /// cancels old ignition events, loops and branch creaks.
    ///
    /// # Errors
    /// Returns the stream error. A busy worker retains plays for the next tick.
    pub fn update(
        &mut self,
        generation: u64,
        dt: f32,
        frame: SpatialFrame,
        env: Environment,
    ) -> Result<(), AudioError> {
        self.tick += 1;
        self.audio.begin_tick(generation, self.tick)?;
        if self.generation.replace(generation) != Some(generation) {
            self.state = State::new(self.state.voices.layout);
        }
        let dt = dt.max(0.0);
        let state = &mut self.state;
        state
            .diesel
            .update(&self.audio, &mut state.voices, env.drive, self.wait, dt)?;
        state.levels = Levels {
            rpm: state.diesel.rpm,
            starts: state.diesel.starts,
            airspeed_mps: state.diesel.airspeed,
            wind: state.diesel.wind_gain,
            creaks: state.levels.creaks,
            ..Levels::default()
        };
        state.canopy(&self.audio, env.tree, dt)?;
        state.water(&self.audio, env, dt)?;
        state.voices.finish();
        self.audio.update(frame)
    }
}

impl State {
    fn new(layout: bank::Layout) -> Self {
        let mut state = Self::default();
        state.voices.layout = layout;
        state
    }

    fn canopy(
        &mut self,
        audio: &GameAudio,
        tree: Option<Canopy>,
        dt: f32,
    ) -> Result<(), AudioError> {
        self.creak_delay = (self.creak_delay - dt).max(0.0);
        if let Some(tree) = tree {
            let gust = ((tree.wind_mps - 4.0) / 10.0).clamp(0.0, 1.0);
            let bend = (tree.bend * 6.0).clamp(0.0, 1.0);
            self.levels.leaves = gust * (0.64 + 0.36 * bend);
            self.voices.sound(
                audio,
                Clip::Leaves,
                Some(tree.position),
                self.levels.leaves,
                0.85 + 0.27 * gust,
            )?;
            if gust > 0.55 && bend > 0.12 && self.creak_delay == 0.0 {
                self.voices.trigger(
                    audio,
                    Clip::Creak,
                    tree.position,
                    0.52 + 0.34 * bend,
                    0.82 + 0.24 * bend,
                )?;
                self.creak_delay = 6.3 - 2.4 * bend;
                self.levels.creaks += 1;
            }
        }
        Ok(())
    }

    fn water(&mut self, audio: &GameAudio, env: Environment, dt: f32) -> Result<(), AudioError> {
        if let Some(shore) = env.shore {
            let wave = (shore.rise_mps.abs() / 1.5).min(1.0);
            let current = (shore.current_mps / 3.0).min(1.0);
            self.levels.waves = 0.34 + 0.40 * wave;
            self.levels.river = 0.54 * current;
            self.voices.sound(
                audio,
                Clip::Waves,
                Some(shore.position),
                self.levels.waves,
                0.97,
            )?;
            self.voices.sound(
                audio,
                Clip::River,
                Some(shore.position),
                self.levels.river,
                0.89 + 0.22 * current,
            )?;
        }
        let Some(boat) = env.boat else {
            self.stern_load = 0.0;
            return Ok(());
        };
        self.stern_load +=
            (boat.throttle.abs().min(1.0) - self.stern_load) * (1.0 - (-dt / 0.29).exp());
        let load = self.stern_load;
        let hz = 60.0 + 47.0 * load;
        self.levels.power = load.sqrt() * (0.73 + 0.23 * load);
        self.voices.sound(
            audio,
            Clip::Outboard,
            Some(boat.engine),
            0.67 * (1.0 - load).sqrt(),
            hz / 60.0,
        )?;
        self.voices.sound(
            audio,
            Clip::Power,
            Some(boat.engine),
            self.levels.power,
            hz / 103.1,
        )?;
        if boat.wet {
            self.levels.propeller = 0.21 + 0.66 * load;
            let wake = (boat.through_water_mps / 6.0).clamp(0.0, 1.0);
            self.levels.wash = (wake.sqrt() * 0.87 + 0.25 * boat.impact_mps).min(1.0);
            self.voices.sound(
                audio,
                Clip::Prop,
                Some(boat.propeller),
                self.levels.propeller,
                hz / 78.1,
            )?;
            self.voices.sound(
                audio,
                Clip::Wash,
                Some(boat.bow),
                self.levels.wash,
                0.87 + 0.25 * wake,
            )?;
        }
        Ok(())
    }
}
