use super::{Renderer, SceneExposure};

impl Renderer {
    /// Exposure scale written into the compose params. Legacy bytes stay at 1.
    pub fn hdr_exposure(&self) -> f64 {
        f64::from(self.gpu.lighting.exposure_scale)
    }

    /// Keep the scene's adapted exposure while a separate preview world is on screen.
    pub fn set_preview_world(&mut self, active: bool) {
        if active == self.scene_exposure.is_some() {
            return;
        }
        self.returning_from_preview = !active;
        if active {
            let lighting = &self.gpu.lighting;
            self.scene_exposure = Some(SceneExposure {
                scale: lighting.exposure_scale,
                ev100: lighting.last_ev100,
                look: lighting.hdr_look,
            });
            self.reset_exposure();
            self.gpu.lighting.hdr_look = None;
        } else if let Some(saved) = self.scene_exposure.take() {
            self.reset_exposure();
            let lighting = &mut self.gpu.lighting;
            lighting.exposure_scale = saved.scale;
            lighting.last_ev100 = saved.ev100;
            lighting.hdr_look = saved.look;
        }
    }

    /// Start exposure adaptation from the initial scale of 1 on the next draw.
    /// Ignore pending histograms from earlier frames. Camera motion, checkpoint
    /// jumps and scene changes never request a reset.
    pub fn reset_exposure(&mut self) {
        let lighting = &mut self.gpu.lighting;
        lighting.meter_pending = [false; 2];
        lighting.meter_ev = None;
        lighting.histogram_counts.clear();
        lighting.last_ev100 = 0.0;
        lighting.exposure_scale = 1.0;
        lighting.exposure_log.clear();
    }
}
