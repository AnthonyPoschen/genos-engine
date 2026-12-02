//! World, music, and UI sums. Master is their sum and is not a bus.
//!
//! A positional source defaults to World. Any other source defaults to Music.
//! UI is explicit. Unity gains leave the pre-bus mix unchanged.

/// A named sum of sound sources.
///
/// Master is the sum of these three after their gains. It is not a variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    World,
    Music,
    Ui,
}

impl Bus {
    /// World when `positional` is set, otherwise Music.
    #[must_use]
    pub const fn for_positional(positional: bool) -> Self {
        if positional {
            Self::World
        } else {
            Self::Music
        }
    }
}

/// A finite bus amplitude. Zero and every non-finite input are silence.
#[derive(Clone, Copy, Debug)]
pub struct BusGain(f32);

impl PartialEq for BusGain {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for BusGain {}

impl BusGain {
    /// Full scale.
    pub const UNITY: Self = Self(1.0);

    /// The bus contributes nothing.
    pub const SILENT: Self = Self(0.0);

    /// A finite positive amplitude. Anything else is [`Self::SILENT`].
    #[must_use]
    pub fn new(value: f32) -> Self {
        if value.is_finite() && value > 0.0 {
            Self(value)
        } else {
            Self::SILENT
        }
    }

    /// The amplitude the mix multiplies.
    #[must_use]
    pub const fn factor(self) -> f32 {
        self.0
    }
}

/// The three bus amplitudes. The callback copies this value. It does not allocate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusGains {
    world: BusGain,
    music: BusGain,
    ui: BusGain,
}

impl BusGains {
    /// Each bus at full scale. `mix` uses this.
    pub const UNITY: Self = Self {
        world: BusGain::UNITY,
        music: BusGain::UNITY,
        ui: BusGain::UNITY,
    };

    /// The amplitude stored for `bus`.
    #[must_use]
    pub const fn get(self, bus: Bus) -> BusGain {
        match bus {
            Bus::World => self.world,
            Bus::Music => self.music,
            Bus::Ui => self.ui,
        }
    }

    /// Replace one amplitude. The other two stay.
    #[must_use]
    pub const fn set(self, bus: Bus, gain: BusGain) -> Self {
        match bus {
            Bus::World => Self {
                world: gain,
                ..self
            },
            Bus::Music => Self {
                music: gain,
                ..self
            },
            Bus::Ui => Self { ui: gain, ..self },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bus, BusGain, BusGains};

    #[test]
    fn positional_defaults_to_world_and_the_rest_to_music() {
        assert_eq!(Bus::for_positional(true), Bus::World);
        assert_eq!(Bus::for_positional(false), Bus::Music);
    }

    #[test]
    fn a_non_finite_gain_is_silence() {
        assert_eq!(BusGain::new(f32::NAN), BusGain::SILENT);
        assert_eq!(BusGain::new(f32::INFINITY), BusGain::SILENT);
        assert_eq!(BusGain::new(-1.0), BusGain::SILENT);
        assert_eq!(BusGain::new(0.0), BusGain::SILENT);
        assert_eq!(BusGain::new(0.5).factor().to_bits(), 0.5f32.to_bits());
        let gains = BusGains::UNITY.set(Bus::Music, BusGain::SILENT);
        assert_eq!(gains.get(Bus::Music), BusGain::SILENT);
        assert_eq!(gains.get(Bus::World), BusGain::UNITY);
        assert_eq!(gains.get(Bus::Ui), BusGain::UNITY);
    }
}
