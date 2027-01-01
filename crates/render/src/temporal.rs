// A frame becomes the history owner only after its queue submission succeeds.
include!("temporal/lamps.rs");

struct Temporal {
    lamps: TemporalLamps,
    pipe: Handle,
    native: Option<NativeAa>,
    mode: Antialias,
    history: [Buffer; 2],
    previous: Option<Camera>,
    previous_weather: u64,
    phase: usize,
    active: bool,
    push: [u32; 32],
}

impl Temporal {
    fn new() -> Self {
        Self {
            lamps: TemporalLamps::default(),
            pipe: std::ptr::null_mut(),
            native: None,
            mode: Antialias::Off,
            history: [Buffer::empty(), Buffer::empty()],
            previous: None,
            previous_weather: 0,
            phase: 0,
            active: false,
            push: [0; 32],
        }
    }

    // Centred, stratified in each axis. Pair opposite offsets so the footprint
    // stays centred even when only the first few frames have accumulated.
    const OFFSETS: [[f32; 2]; 8] = [
        [-3., 1.],
        [3., -1.],
        [1., 5.],
        [-1., -5.],
        [-7., 3.],
        [7., -3.],
        [5., 7.],
        [-5., -7.],
    ];

    fn pattern(&self) -> (&'static [[f32; 2]], f32) {
        // Each cycle spans the pixel and has zero mean. Shorter cycles
        // give new samples more weight. SDK modes use delta.w as a validity flag.
        match self.mode {
            Antialias::Taa2x => (&[[-4., 4.], [4., -4.]], 0.5),
            Antialias::Taa4x => (&[[-2., 6.], [2., -6.], [-6., -2.], [6., 2.]], 0.75),
            Antialias::Taa => (&Self::OFFSETS, 0.90),
            Antialias::Off | Antialias::Fxaa | Antialias::Fsr | Antialias::Dlaa => (&Self::OFFSETS, 1.),
        }
    }

    fn begin(&mut self, camera: &Camera, active: bool, weather: u64) -> [f32; 2] {
        self.active = active;
        if !active {
            self.previous = None;
            return [0.; 2];
        }
        let (right, up, forward) = camera.basis();
        let old = self.previous.as_ref().unwrap_or(camera);
        let (r, u, f) = old.basis();
        let delta = camera.position - old.position;
        // A new packed field can change every sight line even at rest.
        // The hash is computed at upload, so identical resends keep history.
        let valid = self.previous.is_some()
            && (weather == self.previous_weather || !crate::gate::guard(crate::gate::WEATHER_HISTORY))
            && delta.length() < 2.0
            && forward.dot(f) > 0.95
            && up.dot(u) > 0.95
            && (camera.view_tan - old.view_tan).abs() < 0.05 * old.view_tan;
        if !valid {
            self.phase = 0;
        }
        let (offsets, history) = self.pattern();
        let jitter = offsets[self.phase].map(|x| x / 16.);
        let vectors = [
            (right, camera.view_tan),
            (up, jitter[0]),
            (forward, jitter[1]),
            (r, old.view_tan),
            (u, genos_scene::CAMERA_NEAR),
            (f, camera.far),
            (delta, if valid { history } else { 0. }),
        ];
        for (words, (v, w)) in self.push[4..].chunks_exact_mut(4).zip(vectors) {
            words.copy_from_slice(&[v.x, v.y, v.z, w].map(f32::to_bits));
        }
        jitter
    }

    fn submitted(&mut self, camera: &Camera, weather: u64) {
        if self.active {
            self.lamps.submitted();
            self.previous = Some(camera.clone());
            self.previous_weather = weather;
            self.phase = (self.phase + 1) % self.pattern().0.len();
        }
    }
}

impl Gpu {
    fn track_temporal_lamps(&mut self, pack: &Pack) {
        if self.temporal.active && self.lighting.settings.cone.enabled {
            self.temporal.lamps.begin(pack, &self.cone.moving_occluders, self.cone.occluders_changed);
        }
    }

    fn prepare_temporal(&mut self, slot: usize) -> Result<(), String> {
        for index in 0..2 {
            if self.temporal.history[index].buffer.is_null() {
                let bytes = u64::from(self.extent_w) * u64::from(self.extent_h) * 8;
                self.temporal.history[index] =
                    self.make_buffer(bytes, 0x20 | 0x1 | 0x2, Memory::Device)?;
            }
        }
        // Only update the set whose flight fence has retired. The lighting
        // targets can be replaced independently of the presentation targets.
        self.write_aa_buffers(
            slot,
            2,
            [
                self.lighting.gbuf.buffer,
                self.temporal.history[1 - slot].buffer,
                self.temporal.history[slot].buffer,
            ],
        );
        Ok(())
    }
}

#[test]
fn temporal_modes_repeat_centred_offsets_after_the_requested_frame_count() -> Result<(), String> {
    let camera = Camera::new(0., 0., 0.);
    for (name, count) in [("taa2x", 2), ("taa4x", 4), ("taa8x", 8), ("taa", 8)] {
        let mut state = Temporal::new();
        state.mode = Antialias::parse(name)?;
        let mut cycle = Vec::new();
        for _ in 0..count {
            let offset = state.begin(&camera, state.mode.is_temporal(), 0);
            assert!(!cycle.contains(&offset));
            cycle.push(offset);
            state.submitted(&camera, 0);
        }
        for axis in 0..2 {
            assert!(cycle.iter().map(|p| p[axis]).sum::<f32>().abs() < f32::EPSILON);
        }
        assert_eq!(state.begin(&camera, true, 0), cycle[0]);
    }
    Ok(())
}

#[test]
fn camera_cuts_altitude_jumps_and_weather_changes_restart_history() {
    let mut camera = Camera::new(0., 0., 0.);
    let mut state = Temporal::new();
    state.mode = Antialias::Taa;
    let mut frame = |camera: &Camera, weather, submit| {
        state.begin(camera, true, weather);
        if submit {
            state.submitted(camera, weather);
        }
        // Word 31 controls history weight in TAA and reset for native AA.
        f32::from_bits(state.push[31])
    };
    assert_eq!(frame(&camera, 5, true), 0.);
    assert!(frame(&camera, 5, true) > 0.);
    assert_eq!(frame(&camera, 6, false), 0.);
    assert_eq!(frame(&camera, 6, true), 0.);
    camera.position.y += 0.1;
    assert!(frame(&camera, 6, true) > 0.);
    camera.position.y += 3.;
    assert_eq!(frame(&camera, 6, true), 0.);
    camera.set_pose(camera.position, 1.5, 0.);
    assert_eq!(frame(&camera, 6, true), 0.);
    assert!(frame(&camera, 6, true) > 0.);
    assert_eq!(frame(&camera, 0, true), 0.);
}
