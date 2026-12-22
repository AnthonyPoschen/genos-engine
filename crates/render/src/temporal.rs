// A frame becomes the history owner only after its queue submission succeeds.
struct Temporal {
    pipe: Handle,
    native: Option<NativeAa>,
    mode: Antialias,
    history: [Buffer; 2],
    previous: Option<Camera>,
    phase: usize,
    active: bool,
    push: [u32; 32],
}

impl Temporal {
    fn new() -> Self {
        Self {
            pipe: std::ptr::null_mut(),
            native: None,
            mode: Antialias::Off,
            history: [Buffer::empty(), Buffer::empty()],
            previous: None,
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

    fn begin(&mut self, camera: &Camera, active: bool) -> [f32; 2] {
        self.active = active;
        if !active {
            self.previous = None;
            return [0.; 2];
        }
        let (right, up, forward) = camera.basis();
        let old = self.previous.as_ref().unwrap_or(camera);
        let (r, u, f) = old.basis();
        let delta = camera.position - old.position;
        let valid = self.previous.is_some()
            && delta.length() < 2.0
            && forward.dot(f) > 0.95
            && up.dot(u) > 0.95
            && (camera.view_tan - old.view_tan).abs() < 0.05 * old.view_tan;
        if !valid {
            self.phase = 0;
        }
        let jitter = Self::OFFSETS[self.phase].map(|x| x / 16.);
        let vectors = [
            (right, camera.view_tan),
            (up, jitter[0]),
            (forward, jitter[1]),
            (r, old.view_tan),
            (u, genos_scene::CAMERA_NEAR),
            (f, camera.far),
            (delta, if valid { 1. } else { 0. }),
        ];
        for (words, (v, w)) in self.push[4..].chunks_exact_mut(4).zip(vectors) {
            words.copy_from_slice(&[v.x, v.y, v.z, w].map(f32::to_bits));
        }
        jitter
    }

    fn submitted(&mut self, camera: &Camera) {
        if self.active {
            self.previous = Some(camera.clone());
            self.phase = (self.phase + 1) % Self::OFFSETS.len();
        }
    }
}

impl Gpu {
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
