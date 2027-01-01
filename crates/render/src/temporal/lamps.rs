// Track the exact inputs used to shade the last submitted frame. A failed
// acquire, or a loading-screen sync without a draw, must not advance them.
#[derive(Clone, Copy, PartialEq)]
struct LocalLamp {
    source: pack::GpuLamp,
    beam: Option<genos_scene::Spotlight>,
}

#[derive(Default)]
struct TemporalLamps {
    previous_blockers: Vec<u32>,
    blockers: Vec<u32>,
    previous: Vec<LocalLamp>,
    current: Vec<LocalLamp>,
    // Eye-relative centre and half extent enclosing both old and new light.
    changed: [f32; 4],
}

impl TemporalLamps {
    fn begin(&mut self, scene: &Pack, blockers: &[u32], occluders_changed: bool) {
        let mut beams = scene.spotlights.iter().peekable();
        self.current.clear();
        for (i, &source) in scene.lamps.iter().enumerate() {
            let beam = beams.next_if(|entry| entry.0 == i).map(|entry| entry.1);
            if !source.directional {
                self.current.push(LocalLamp { source, beam });
            }
        }
        self.blockers.clear();
        if !scene.spotlights.is_empty() {
            self.blockers.extend_from_slice(blockers);
        }
        self.changed = self.bounds(
            scene.eye,
            occluders_changed || self.blockers != self.previous_blockers,
        );
    }

    fn bounds(&self, eye: [f32; 3], refresh_beams: bool) -> [f32; 4] {
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        for i in 0..self.previous.len().max(self.current.len()) {
            let old = self.previous.get(i);
            let new = self.current.get(i);
            if old == new && !(refresh_beams && new.is_some_and(|lamp| lamp.beam.is_some())) {
                continue;
            }
            for light in old.into_iter().chain(new) {
                // Static lamps can illuminate any part of the retained field.
                if light.beam.is_none() {
                    return [0., 0., 0., f32::MAX];
                }
                let r = light.source.range + pack::BEAM_PAD;
                for j in 0..3 {
                    let v = light.source.pos[j] - eye[j];
                    low[j] = low[j].min(v - r);
                    high[j] = high[j].max(v + r);
                }
            }
        }
        if high[0] < low[0] {
            return [0.; 4];
        }
        let mut bounds = [0_f32; 4];
        for j in 0..3 {
            bounds[j] = (low[j] + high[j]) * 0.5;
            bounds[3] = bounds[3].max((high[j] - low[j]) * 0.5);
        }
        bounds
    }

    fn submitted(&mut self) {
        std::mem::swap(&mut self.previous_blockers, &mut self.blockers);
        std::mem::swap(&mut self.previous, &mut self.current);
    }
}

#[test]
fn light_changes_cover_both_ends_of_a_move_until_submission() {
    let headlight = |x| LocalLamp {
        source: pack::GpuLamp {
            pos: [x, 2., 0.],
            color: [1.; 3],
            directional: false,
            range: 10.,
        },
        beam: Some(genos_scene::Spotlight {
            axis: genos_scene::Vec3::Z,
            range_m: 10.,
            outer_cos: 0.9,
            soft_spill: true,
        }),
    };
    let eye = [100., 0., 0.];
    let mut lamps = TemporalLamps::default();
    lamps.current.push(headlight(100.));
    lamps.submitted();
    lamps.current.push(headlight(120.));
    assert_eq!(
        lamps.bounds(eye, false),
        [10., 2., 0., 20. + pack::BEAM_PAD]
    );
    // A retry after a missed acquire must still include the old source.
    lamps.current[0] = headlight(140.);
    assert_eq!(
        lamps.bounds(eye, false),
        [20., 2., 0., 30. + pack::BEAM_PAD]
    );
    lamps.submitted();
    lamps.current[0] = headlight(140.);
    assert_eq!(lamps.bounds(eye, false), [0.; 4]);
    let affected = [40., 2., 0., 10. + pack::BEAM_PAD];
    assert_eq!(lamps.bounds(eye, true), affected);
    lamps.current.clear();
    assert_eq!(lamps.bounds(eye, false), affected);
}
