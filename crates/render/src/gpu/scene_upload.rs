use super::{lighting_scene_key, lighting_trace_key, pack, Gpu, Pack};

impl Gpu {
    pub(super) fn upload_scene(&mut self, pack: &Pack) -> Result<(), String> {
        if crate::scene_delta_trace() {
            let sun = pack
                .lamps
                .iter()
                .find(|l| l.directional)
                .map(|l| (l.pos, l.color));
            eprintln!("atmosphere_upload preset={:?} eye={:?} sky={:?} sun={sun:?} extinction={} weather_bytes={} night={:?} exposure={} ev={} output={:?}",
                self.lighting.settings.preset, pack.eye, pack.sky, pack.atmosphere_per_km,
                pack.weather.as_ref().map_or(0, |w| w.len()), pack.night_sky, self.lighting.exposure_scale,
                self.lighting.last_ev100, self.hdr_output);
        }
        self.cone.beams = u32::try_from(pack.spotlights.len()).unwrap_or(0);
        self.frame_bytes = pack::encode_scene(pack, std::mem::take(&mut self.frame_bytes));
        self.weather_shadow.prepare(pack, self.frame_bytes.len(), self.full_sky);
        self.lighting.light_scene = lighting_scene_key(pack, &self.frame_bytes);
        self.lighting.trace_key = lighting_trace_key(pack);
        if self.cone.occluders != pack.occs {
            self.cone.occluders.clone_from(&pack.occs);
            self.cone.occluders_changed = true;
        }
        self.note_lighting_sun(pack);
        self.background = pack.sky.map(crate::mesh::tone);
        Ok(())
    }

    /// Bring audio's copy of the occluders up to the latest scene (only when audio
    /// asks: the frame itself reads the resident scene).
    pub(super) fn sync_audio_scene(&self) -> Result<(), String> {
        if self.frame_bytes.is_empty() {
            return Ok(());
        }
        let len = self
            .frame_bytes
            .len()
            .min(usize::try_from(self.scene_buf.size).unwrap_or(usize::MAX));
        self.write_buffer(&self.scene_buf, &self.frame_bytes[..len])
    }
}
