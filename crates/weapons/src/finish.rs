//! A weapon instance's finish: how worn and how dirty it is.
//!
//! Two values from 0 to 1. `wear` bares high and handled edges (steel to
//! bright, wood finish rubbed off, bluing and paint worn), `dirt` puts grime
//! in recesses and on lower surfaces. They drive every part material of the
//! weapon and its attachments at once through the baked finish layers
//! (`genos_meshkernel::finish`). An instance carries them as two bytes,
//! replicated with the instance when it spawns (they do not change per tick).
//! The `.weapon` field `finish` gives a new instance's values.

use genos_json::Value;

/// Bytes in one encoded finish.
pub const FINISH_BYTES: usize = 2;

/// Wear and dirt, each in 255 steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Finish {
    pub wear: u8,
    pub dirt: u8,
}

/// The nearest step (0 to 255) of a value in 0 to 1, without a float-to-integer cast.
fn step(v: f64) -> u8 {
    let x = (v.clamp(0.0, 1.0) * 255.0).round();
    let (mut lo, mut hi) = (0_u8, 255_u8);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if f64::from(mid) < x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

impl Finish {
    /// A finish from values in 0 to 1 (clamped).
    #[must_use]
    pub fn new(wear: f64, dirt: f64) -> Finish {
        Finish { wear: step(wear), dirt: step(dirt) }
    }

    #[must_use]
    pub fn wear(self) -> f64 {
        f64::from(self.wear) / 255.0
    }

    #[must_use]
    pub fn dirt(self) -> f64 {
        f64::from(self.dirt) / 255.0
    }

    /// This finish with `wear` and `dirt` changed where given.
    #[must_use]
    pub fn with(self, wear: Option<f64>, dirt: Option<f64>) -> Finish {
        Finish { wear: wear.map_or(self.wear, step), dirt: dirt.map_or(self.dirt, step) }
    }

    #[must_use]
    pub fn encode(self) -> [u8; FINISH_BYTES] {
        [self.wear, self.dirt]
    }

    #[must_use]
    pub fn decode(bytes: [u8; FINISH_BYTES]) -> Finish {
        Finish { wear: bytes[0], dirt: bytes[1] }
    }

    /// The `.weapon` field `finish` (`{"wear": W, "dirt": D}`); `None` when absent.
    ///
    /// # Errors
    /// A value is not a number from 0 to 1.
    pub fn from_json(value: Option<&Value>) -> Result<Option<Finish>, String> {
        let Some(v) = value.filter(|v| !matches!(v, Value::Null)) else { return Ok(None) };
        let read = |key: &str| -> Result<f64, String> {
            let x = v.get(key).and_then(Value::as_f64).ok_or_else(|| format!("{key} is a number"))?;
            if (0.0..=1.0).contains(&x) {
                Ok(x)
            } else {
                Err(format!("{key} {x} is outside 0 to 1"))
            }
        };
        Ok(Some(Finish::new(read("wear")?, read("dirt")?)))
    }

    #[must_use]
    pub fn to_json(self) -> Value {
        genos_json::object([("wear", genos_json::float(self.wear())), ("dirt", genos_json::float(self.dirt()))])
    }
}
