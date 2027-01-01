// A cell holds a bit for each local beam. A world-space grid includes hits
// behind the camera and works for both the original beam and its first bounce.
const SIDE: usize = 16;
pub(crate) const BEAM_PAD: f32 = 8.125; // 8 m bounce support plus coordinate rounding and surface lift

pub(super) fn beam_grid(pack: &super::Pack, count: usize, available: usize) -> Vec<u32> {
    let stride = count.div_ceil(32);
    let size = 4 + SIDE * SIDE * stride;
    if count < 3 || size > available {
        return Vec::new();
    }
    let lamps = || {
        pack.spotlights[..count]
            .iter()
            .map(|&(id, _)| &pack.lamps[id])
    };
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for lamp in lamps() {
        let r = lamp.range + BEAM_PAD;
        for (i, v) in [lamp.pos[0], lamp.pos[2]].into_iter().enumerate() {
            lo[i] = lo[i].min(v - r);
            hi[i] = hi[i].max(v + r);
        }
    }
    let cell = (hi[0] - lo[0]).max(hi[1] - lo[1]) / 16.;
    if !cell.is_finite() || cell <= 0. {
        return Vec::new();
    }
    let Ok(stride_words) = u32::try_from(stride) else {
        return Vec::new();
    };
    let mut grid = vec![0; size];
    grid[..4].copy_from_slice(&[
        lo[0].to_bits(),
        lo[1].to_bits(),
        cell.to_bits(),
        stride_words,
    ]);
    for (beam, lamp) in lamps().enumerate() {
        let r = lamp.range + BEAM_PAD;
        let cells = |v: f32| {
            let index = |x: f32| ((x / cell) as usize).min(SIDE - 1);
            index(v - r)..=index(v + r)
        };
        for z in cells(lamp.pos[2] - lo[1]) {
            for x in cells(lamp.pos[0] - lo[0]) {
                let at = 4 + (z * SIDE + x) * stride;
                grid[at + beam / 32] |= 1 << (beam % 32);
            }
        }
    }
    grid
}
