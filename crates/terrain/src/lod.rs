use crate::{Terrain, CELL_M};

/// Distance bands for a square inset that replaces 64 regional intervals.
#[derive(Clone, Copy)]
pub struct InsetLod {
    corner: [f32; 2],
    height: [f32; 2],
    width: f32,
    divisions: u16,
}

const EXIT: f32 = 1.1;
const OUTER: f32 = 3.6;

impl InsetLod {
    /// # Errors
    /// Returns an error for a misaligned inset or an invalid regional scale.
    pub fn new(data: &Terrain, spacing: f32, offset_y: f32) -> Result<Self, String> {
        let [nx, nz] = data.cells();
        if nx != nz || !matches!(nx, 1 | 2 | 4) {
            return Err("insets must be a square of 1, 2 or 4 cells per side".into());
        }
        let divisions = u16::try_from(nx).map_err(|_| "inset too large")?;
        let origin = data.origin();
        if origin
            .iter()
            .any(|v| v.rem_euclid(i32::from(divisions)) != 0)
        {
            return Err("inset origin must align with a whole parent patch".into());
        }
        let width = spacing * f32::from(CELL_M / 4);
        if !width.is_finite() || width <= 0.0 || !offset_y.is_finite() {
            return Err("expected positive spacing and a finite height offset".into());
        }
        Ok(Self {
            corner: origin
                .map(|v| genos_math::f32_from_f64(f64::from(v / i32::from(divisions))) * width),
            height: data.height_m().map(|h| h + offset_y),
            width,
            divisions,
        })
    }

    #[must_use]
    pub fn divisions(self) -> u16 {
        self.divisions
    }

    #[must_use]
    pub fn last_step(self) -> u16 {
        self.divisions * 2
    }

    fn distance(self, [x, y, z]: [f32; 3], cell: Option<[u16; 2]>) -> f32 {
        let [left, top] = self.corner;
        let [low, high] = self.height;
        let mut dx = (x - left) / self.width;
        let mut dz = (z - top) / self.width;
        let dy = (y - y.clamp(low, high)) / self.width;
        let mut side = 1.0;
        if let Some([col, row]) = cell {
            side /= f32::from(self.divisions);
            dx -= f32::from(col) * side;
            dz -= f32::from(row) * side;
        }
        dx -= dx.clamp(0., side);
        dz -= dz.clamp(0., side);
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// The entire inset hands off to its parent together.
    #[must_use]
    pub fn visible(self, eye: [f32; 3], resident: bool) -> bool {
        self.distance(eye, None) <= OUTER * if resident { EXIT } else { 1.0 }
    }

    fn radius(self, step: u16) -> f32 {
        1.5 * f32::from(step) / f32::from(self.divisions)
    }

    /// Interior sample stride for a zero-based local cell. Use zero for a cold start.
    #[must_use]
    pub fn step(self, eye: [f32; 3], cell: [u16; 2], previous: u16) -> u16 {
        let distance = self.distance(eye, Some(cell));
        let mut step = 1;
        while step < self.last_step() {
            let limit = if previous != 0 && previous <= step {
                EXIT
            } else {
                1.0
            };
            if distance <= self.radius(step) * limit {
                break;
            }
            step *= 2;
        }
        step
    }

    /// Weight of the next coarser mesh for the currently installed stride.
    #[must_use]
    pub fn blend(self, eye: [f32; 3], cell: [u16; 2], step: u16) -> f32 {
        let ratio = if step == self.last_step() {
            self.distance(eye, None) / OUTER
        } else {
            self.distance(eye, Some(cell)) / self.radius(step)
        };
        let t = ((ratio - 0.70) / 0.25).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}
