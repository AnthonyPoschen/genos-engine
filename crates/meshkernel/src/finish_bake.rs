//! The finish layer of the mesh build (`genos-mesh-build --finish-layers`):
//! per texel, the wear value at which the texel turns bare and its dirt
//! cavity, so a runtime `wear` and `dirt` ([`crate::finish::compose`]) give
//! the maps a bake at those values gives, without a new bake. The record is
//! `docs/systems/material-recipes.md`.

use crate::bake_maps::{to_u8, BakeResult, LowSample};
use crate::edge_field::EdgeField;
use crate::material_bake::{
    noise3, scale3, seeded, MaterialSlot, CHIP_M, DIRT_REACH_M, FACE_WEAR_M, MOTTLE_M, WEAR_GROW_M, WEAR_REACH_M, WEAR_REACH_TEXELS, WEAR_TURN, WEAR_TURN_DROP, WEAR_WIDE,
};
use crate::vec3::V3;

/// The wear values the edge turning is read at; between them it is
/// interpolated. The turning ball grows with wear, so one reading does not
/// serve every wear.
const LEVELS: [f64; 3] = [0.1, 0.4, 1.0];

/// The steps of the wear threshold: byte `k` (1 to 254) is wear `k / 254`;
/// 255 never wears.
const STEPS: u8 = 254;

/// The local convex turning in the wear ball (as `material_bake::wear_field`).
fn convex(field: &EdgeField, p: V3, reach: f64) -> f64 {
    let near = field.turning(p, reach).convex;
    let wide = field.turning(p, reach * WEAR_WIDE).convex;
    (near - wide / WEAR_WIDE).max(0.0) * WEAR_WIDE / (WEAR_WIDE - 1.0)
}

fn interpolate(values: [f64; 3], w: f64) -> f64 {
    if w <= LEVELS[0] {
        return values[0];
    }
    for k in 0..2 {
        if w <= LEVELS[k + 1] {
            let t = (w - LEVELS[k]) / (LEVELS[k + 1] - LEVELS[k]);
            return values[k] + (values[k + 1] - values[k]) * t;
        }
    }
    values[2]
}

/// The least wear (byte, 1 to 254) at which the wear field at `p` is over 0,
/// or 255 when no wear up to 1 bares it.
fn threshold(index: usize, p: V3, ao: f64, texel: f64, field: &EdgeField) -> u8 {
    let at = seeded(index, p);
    let reach = |w: f64| (WEAR_REACH_M + WEAR_GROW_M * w).max(WEAR_REACH_TEXELS * texel);
    let turned = LEVELS.map(|w| convex(field, p, reach(w)));
    let chip = 0.5 * noise3(scale3(at, 1.0 / CHIP_M)) + 0.3 * noise3(scale3(at, 2.5 / CHIP_M)) + 0.2 * noise3(scale3(at, 0.4 / CHIP_M));
    let exposure = 0.7 + 0.3 * ao;
    let noise = 0.7 * noise3(scale3(at, 1.0 / FACE_WEAR_M)) + 0.3 * noise3(scale3(at, 2.7 / FACE_WEAR_M));
    let patch = noise.mul_add(0.5, 0.5);
    for k in 1..=STEPS {
        let w = f64::from(k) / f64::from(STEPS);
        let edge = interpolate(turned, w) * exposure * (1.0 + 0.8 * chip) - (WEAR_TURN - WEAR_TURN_DROP * w);
        let face_amount = ((w - 0.5) / 0.5).clamp(0.0, 1.0);
        let face = if face_amount > 0.0 { 2.0 * (patch * ao - (1.0 - 0.35 * face_amount)) } else { f64::NEG_INFINITY };
        if edge.max(face) > 0.0 {
            return k;
        }
    }
    u8::MAX
}

/// The dirt cavity at a texel (0 to 1): what `material_bake::shade_texel`
/// multiplies by the dirt value.
fn cavity(index: usize, sample: &LowSample, hit: V3, ao: f64, field: &EdgeField) -> f64 {
    let at = seeded(index, sample.pos);
    let mottle = noise3(scale3(at, 1.0 / MOTTLE_M));
    let reach = DIRT_REACH_M.max(WEAR_REACH_TEXELS * sample.texel);
    let concave = (field.turning(hit, reach).concave / std::f64::consts::FRAC_PI_2).min(1.0);
    ((concave + (1.0 - ao) * 0.8).clamp(0.0, 1.0) * (0.75 + 0.25 * mottle)).clamp(0.0, 1.0)
}

/// The finish map: 4 bytes a texel (R wear threshold, G dirt cavity, B
/// material index, A 255 where covered). `wear_field` is the edge field the
/// wear reads (without the edges of materials that do not wear), `field`
/// the one dirt reads.
pub(crate) fn finish_map(samples: &[Option<LowSample>], ids: &[u16], hits: &[V3], baked: &BakeResult, slots: &[MaterialSlot], wear_field: &EdgeField, field: &EdgeField) -> Vec<u8> {
    let mut out = vec![0_u8; samples.len() * 4];
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).clamp(1, 8);
    let per = samples.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, part) in out.chunks_mut(per * 4).enumerate() {
            let first = chunk * per;
            scope.spawn(move || {
                for (k, px) in part.chunks_mut(4).enumerate() {
                    let at = first + k;
                    let (Some(Some(sample)), Some(id)) = (samples.get(at), ids.get(at)) else {
                        continue;
                    };
                    let Some(slot) = slots.get(usize::from(*id)) else {
                        continue;
                    };
                    let index = usize::from(*id);
                    let ao = f64::from(baked.ao_rgb[at * 3]) / 255.0;
                    let hit = hits.get(at).copied().unwrap_or(sample.pos);
                    let defaults = slot.recipe.values(&[]).unwrap_or(slot.values);
                    px[0] = if defaults.wear > 0.0 { threshold(index, hit, ao, sample.texel.max(1.0e-9), wear_field) } else { u8::MAX };
                    px[1] = if defaults.dirt > 0.0 { to_u8(cavity(index, sample, hit, ao, field) * 255.0) } else { 0 };
                    px[2] = u8::try_from(*id).unwrap_or(u8::MAX);
                    px[3] = u8::MAX;
                }
            });
        }
    });
    out
}
