use genos_render::{Renderer, World};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Performance {
    last: Option<Instant>,
    pub rows: Vec<(String, String)>,
}

impl Performance {
    pub fn update(&mut self, renderer: &mut Renderer, world: &World, stall: f64) {
        if self
            .last
            .is_some_and(|last| last.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        self.last = Some(Instant::now());
        self.rows.clear();
        let ms = |v: f64| format!("{v:.2} ms");
        let fog = renderer.fog_frame_probe(&world.scene.fog, world.scene.lighting.preset);
        self.rows.push(("Longest stall".into(), ms(stall)));
        self.rows.push(("Fog".into(), ms(fog.pass_ms)));
        if let Some(s) = renderer.gi_metrics_samples().last() {
            for (name, time) in [
                ("Lighting", s.lighting_ms),
                ("Direct light", s.direct_ms),
                ("A-trous filter", s.atrous_ms),
                ("Compose", s.compose_ms),
                ("Trace", s.trace_ms),
                ("Filter", s.filter_ms),
                ("Gather", s.gather_ms),
                ("Resolve", s.resolve_ms),
            ] {
                self.rows.push((name.into(), ms(time)));
            }
            self.rows.extend([
                ("Rays".into(), s.rays.to_string()),
                (
                    "Cache refreshes".into(),
                    s.cache_entries_refreshed.to_string(),
                ),
                ("Lights shaded".into(), s.lamps_shaded.to_string()),
            ]);
        } else {
            self.rows
                .push(("Lighting timings".into(), "Unavailable".into()));
        }
    }
}
