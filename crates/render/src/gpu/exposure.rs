use super::{ParentLayer, Renderer};

impl Renderer {
    /// Exposure scale written into the compose params. Legacy bytes stay at 1.
    pub fn hdr_exposure(&self) -> f64 {
        f64::from(self.gpu.lighting.exposure_scale)
    }

    /// Compatibility for a single preview over the field.
    pub fn set_preview_world(&mut self, active: bool) {
        self.set_world_layer_depth(usize::from(active));
    }

    /// Match a menu stack before drawing its top world. Zero draws the root.
    pub fn set_world_layer_depth(&mut self, depth: usize) {
        while self.layers.len() > depth {
            self.pop_world_layer();
        }
        while self.layers.len() < depth {
            self.push_world_layer();
        }
    }

    /// Suspend the current view. Geometry remains available in the shared
    /// residency budget, including assets first encountered in a child.
    pub fn push_world_layer(&mut self) {
        self.expected_parent = None;
        self.returning_from_preview = false;
        let lighting = &self.gpu.lighting;
        self.layers.push(ParentLayer {
            identity: self.world_identity,
            shape_keys: std::mem::take(&mut self.shape_keys),
            pool_objects: std::mem::take(&mut self.pool_objects),
            scale: lighting.exposure_scale,
            ev100: lighting.last_ev100,
            look: lighting.hdr_look,
        });
        self.reset_exposure();
        self.gpu.lighting.hdr_look = None;
    }

    /// Resume the parent on the next draw. Popping the root is a no-op.
    pub fn pop_world_layer(&mut self) {
        let Some(saved) = self.layers.pop() else { return };
        self.expected_parent = Some(saved.identity);
        self.returning_from_preview = true;
        self.shape_keys = saved.shape_keys;
        self.pool_objects = saved.pool_objects;
        self.reset_exposure();
        let lighting = &mut self.gpu.lighting;
        lighting.exposure_scale = saved.scale;
        lighting.last_ev100 = saved.ev100;
        lighting.hdr_look = saved.look;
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
