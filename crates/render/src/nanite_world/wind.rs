//! Screen-space wind uses the same camera depth and scope density as foliage detail.
use super::{WIND_BONES_PER_CHAIN, WIND_PHASE_BUCKETS};

const FADE_BITS: u32 = 5;
pub(super) const FULL: u8 = 1 << FADE_BITS;

/// The near edge gives a conservative projected span. Keep the wind phase
/// independent of the lens so zooming back in resumes the current gust.
pub(super) fn level(extent: f32, depth: f32, focal: f32) -> u8 {
    let nearest = depth - extent;
    if nearest <= 0. || !focal.is_finite() || focal <= 0. || extent <= 0. {
        return FULL;
    }
    let projected = extent * focal;
    if projected <= 12. * nearest {
        return 0;
    }
    if projected >= 40. * nearest {
        return FULL;
    }
    let t = (projected / nearest - 12.) / 28.;
    let smooth = t * t * (3. - 2. * t);
    crate::gltf_draw::quantize_u8(smooth * f32::from(FULL) / 255.)
}

/// Only transition bands in use need extra chains. Preserve the indices of
/// both the full-strength bones and their precomputed vertex blends.
pub(super) struct FadeChains {
    bases: [[u32; WIND_PHASE_BUCKETS]; 1 << FADE_BITS],
}

impl FadeChains {
    pub(super) fn new() -> Self {
        Self {
            bases: [[0; WIND_PHASE_BUCKETS]; 1 << FADE_BITS],
        }
    }

    pub(super) fn base(&mut self, bones: &mut Vec<[f32; 16]>, phase: u32, level: u8) -> u32 {
        if level == 0 {
            return 0;
        }
        if level == FULL {
            return phase;
        }
        let start = usize::try_from(phase).unwrap_or(0);
        let slot = &mut self.bases[usize::from(level)][start / WIND_BONES_PER_CHAIN];
        if *slot == 0 {
            let strength = f32::from(level) / f32::from(FULL);
            let identity = bones[0];
            *slot = u32::try_from(bones.len()).unwrap_or(0);
            for index in start..start + WIND_BONES_PER_CHAIN {
                let matrix = bones[index];
                bones.push(std::array::from_fn(|i| {
                    identity[i] + (matrix[i] - identity[i]) * strength
                }));
            }
        }
        *slot
    }
}
