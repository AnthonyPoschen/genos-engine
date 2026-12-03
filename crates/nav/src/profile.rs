//! Agent profiles. The radius is an erosion of the voxel, so one mesh is baked
//! per profile.

use crate::{CELL_HEIGHT_MM, CELL_MM};

/// Which fixed profile a bake uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProfileId {
    /// Radius 0.30 m, height 1.80 m, step 0.40 m, slope 45°.
    WalkerHuman,
    /// Radius 0.60 m, height 2.20 m, step 0.50 m, slope 40°.
    WalkerLarge,
    /// Radius is the chassis half-width plus 0.20 m. Step 0.20 m, slope 25°.
    GroundVehicle,
}

/// The radius, height, step, and slope a tile is baked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentProfile {
    id: ProfileId,
    radius_mm: i32,
    height_mm: i32,
    step_mm: i32,
    /// `tan(max slope) * 1000`. A surface is walkable when
    /// `rise * 1000 <= run * slope_milli`. 1000 is 45°.
    slope_milli: i32,
}

impl AgentProfile {
    /// `walker_human` from ADR 0043.
    #[must_use]
    pub const fn walker_human() -> Self {
        Self {
            id: ProfileId::WalkerHuman,
            radius_mm: 300,
            height_mm: 1_800,
            step_mm: 400,
            slope_milli: 1_000,
        }
    }

    /// `walker_large` from ADR 0043.
    #[must_use]
    pub const fn walker_large() -> Self {
        Self {
            id: ProfileId::WalkerLarge,
            radius_mm: 600,
            height_mm: 2_200,
            step_mm: 500,
            slope_milli: 839,
        }
    }

    /// `ground_vehicle`. `half_width_mm` is the chassis half-width.
    /// The baked radius is that width plus 0.20 m.
    #[must_use]
    pub const fn ground_vehicle(half_width_mm: i32, height_mm: i32) -> Self {
        Self {
            id: ProfileId::GroundVehicle,
            radius_mm: half_width_mm.saturating_add(200),
            height_mm,
            step_mm: 200,
            slope_milli: 466,
        }
    }

    /// Profile id.
    #[must_use]
    pub const fn id(self) -> ProfileId {
        self.id
    }

    /// Agent radius in millimetres.
    #[must_use]
    pub const fn radius_mm(self) -> i32 {
        self.radius_mm
    }

    /// Agent height in millimetres.
    #[must_use]
    pub const fn height_mm(self) -> i32 {
        self.height_mm
    }

    /// Maximum step in millimetres.
    #[must_use]
    pub const fn step_mm(self) -> i32 {
        self.step_mm
    }

    /// `tan(max slope) * 1000`.
    #[must_use]
    pub const fn slope_milli(self) -> i32 {
        self.slope_milli
    }

    /// Recast's `ceil(radius / cell)`.
    #[must_use]
    pub const fn radius_cells(self) -> i32 {
        ceil_div_const(self.radius_mm, CELL_MM)
    }

    /// Recast's `ceil(height / cell height)`.
    #[must_use]
    pub const fn height_voxels(self) -> i32 {
        ceil_div_const(self.height_mm, CELL_HEIGHT_MM)
    }

    /// Recast's `floor(step / cell height)`.
    #[must_use]
    pub const fn climb_voxels(self) -> i32 {
        self.step_mm / CELL_HEIGHT_MM
    }
}

/// Ceiling division for non-negative values.
const fn ceil_div_const(value: i32, divisor: i32) -> i32 {
    if value <= 0 {
        0
    } else {
        value / divisor + if value % divisor != 0 { 1 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_voxels_match_the_cell() {
        let profile = AgentProfile::walker_human();
        assert_eq!(profile.radius_cells(), 2);
        assert_eq!(profile.height_voxels(), 9);
        assert_eq!(profile.climb_voxels(), 2);
    }
}
