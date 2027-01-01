//! Project view limits are transient. Leave the scene camera and lighting intact.
use super::{Camera, Renderer};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct ViewQuality {
    far: Option<f32>,
    shadows: Option<u8>,
}

impl Renderer {
    /// Limit this view's far plane and direct shadows. Passing `None` for
    /// either control restores that part of the scene's rendering.
    /// Shadow levels run from off (0) through near (1), medium (2) and full (3).
    pub fn set_view_quality(&mut self, distance_m: Option<f32>, shadows: Option<u8>) {
        self.gpu.lighting.view_quality = ViewQuality {
            far: distance_m.filter(|m| m.is_finite() && *m >= 1.),
            shadows: shadows.filter(|&q| q <= 3),
        };
    }
}

impl ViewQuality {
    pub(super) const fn far_limit(self) -> f32 {
        match self.far {
            Some(far) => far,
            None => 0.0,
        }
    }

    pub(super) fn limited_camera(self, camera: &Camera) -> Option<Camera> {
        let far = self.far.filter(|&far| far < camera.far)?;
        let mut limited = camera.clone();
        limited.far = far;
        Some(limited)
    }

    pub(super) fn apply(self, lighting: &mut genos_scene::LightingSettings) {
        if let Some(grade) = self.shadows {
            lighting.shadows.enabled = grade != 0;
            // Match the engine presets without changing indirect lighting.
            lighting.cone.moving_rays = match grade {
                0 | 1 => 5,
                2 => 13,
                _ => 21,
            };
        }
    }

    // Bits 27 and 28 of cone lamp.x, shared with cone_shadow_range.glsl.
    pub(super) fn cone_flags(self, enabled: bool) -> u32 {
        let range = match self.shadows {
            Some(_) if !enabled => 3,
            Some(1) => 1,
            Some(2) => 2,
            _ => 0,
        };
        range << 27
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_scene::{LightingPreset, LightingSettings};

    #[test]
    fn limits_are_per_view_and_never_extend_the_scene() {
        let mut camera = Camera::opening();
        camera.far = 65_000.;
        let scene = LightingSettings::preset(LightingPreset::High);
        for (grade, rays, flag) in [(0, 5, 3), (1, 5, 1), (2, 13, 2), (3, 21, 0)] {
            let quality = ViewQuality {
                far: Some(2000.),
                shadows: Some(grade),
            };
            let mut lights = scene.clone();
            quality.apply(&mut lights);
            assert_eq!(lights.shadows.enabled, grade != 0);
            assert_eq!(lights.cone.moving_rays, rays);
            assert_eq!(quality.cone_flags(lights.shadows.enabled), flag << 27);
            assert_eq!(quality.limited_camera(&camera).map(|c| c.far), Some(2000.));
        }
        let default = ViewQuality::default();
        assert!(default.limited_camera(&camera).is_none());
        assert_eq!(camera.far.to_bits(), 65_000_f32.to_bits());
        assert_eq!(default.cone_flags(true), 0);
        let beyond = ViewQuality {
            far: Some(80_000.),
            ..default
        };
        assert!(beyond.limited_camera(&camera).is_none());
    }
}
