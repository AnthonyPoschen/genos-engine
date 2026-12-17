#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![expect(clippy::cast_lossless, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::cast_possible_truncation, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::cast_possible_wrap, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::cast_precision_loss, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::cast_sign_loss, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::many_single_char_names, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::needless_range_loop, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::single_match_else, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::too_many_lines, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::unnecessary_cast, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![cfg_attr(test, expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails"))]

//! Mesh SDF instances for the GPU software tracer (GI phase 2).
//!
//! A traced mesh carries its baked signed distance field (genos-bake); every placed
//! instance of it is one [`FieldInstance`] in `World::fields`. Each frame the
//! instances and the shared SDFs pack into one word buffer that `mesh_field.glsl`
//! sphere-traces behind the tracer interface (`trace_ray` / `trace_occluded`).
//!
//! Word layout (all `u32`, floats as bits):
//!
//! ```text
//! [0]  instance count   [1] max march steps   [2] emission table word (0: none)
//! [3] thin skin, world metres (f32)
//! [4] landscape sun tree offset (0: none)
//! per instance, 32 words from word 5:
//!   0..12  world -> object rows (3 x vec4: m0 m1 m2 t)
//!   12..15 world bounds low, 15 distance scale (object metres -> world metres)
//!   16..19 world bounds high, 19 albedo (unpackUnorm4x8; a = 1 when two-sided)
//!   20..23 grid origin (object), 23 voxel
//!   24..27 grid size in bricks (x y z), 27 brick table word
//!   28 band, 29 coarse band, 30 reserved, 31 bit 0 thin, bit 1 bricks carry albedo
//! brick table: one word per cell, either the coarse distance byte (0..=255)
//!   or the absolute word offset of the fine brick plus 256
//! brick: 128 words, 512 distances as bytes, x fastest; a level field adds a 129th
//!   word, the brick's mean albedo (unpackUnorm4x8)
//! emission table (GI): one word per instance, shared-exponent RGB (9e5)
//! ```

use std::sync::Arc;

use genos_bake::{MeshSdf, BRICK};

/// Words per instance record.
pub const FIELD_RECORD: usize = 32;
/// Header words before the first record.
pub const FIELD_HEADER: usize = 5;
/// Most sphere-trace steps one instance takes per ray.
pub const FIELD_STEPS: u32 = 96;
/// Reserve all byte values for coarse distances. Matches `MF_BRICK_BIAS` in `mesh_field.glsl`.
const FIELD_BRICK_BIAS: u32 = 256;

/// One placed, traced mesh.
#[derive(Clone, Debug)]
pub struct FieldInstance {
    pub sdf: Arc<MeshSdf>,
    /// Object -> world, column-major.
    pub pose: [f32; 16],
    /// Mean diffuse albedo, linear.
    pub albedo: [f32; 3],
    /// Mean emitted light, linear (GI only).
    pub emission: [f32; 3],
    /// The world object whose `hidden` flag this instance follows, if any.
    pub object: Option<usize>,
}

impl FieldInstance {
    /// World-space bounds of the SDF grid.
    pub fn world_bounds(&self) -> ([f32; 3], [f32; 3]) {
        let s = &self.sdf;
        let size = s.voxel * BRICK as f32;
        let hi: [f32; 3] = std::array::from_fn(|a| s.origin[a] + s.bricks_dims[a] as f32 * size);
        let (mut lo_w, mut hi_w) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for k in 0..8 {
            let c = [
                if k & 1 == 0 { s.origin[0] } else { hi[0] },
                if k & 2 == 0 { s.origin[1] } else { hi[1] },
                if k & 4 == 0 { s.origin[2] } else { hi[2] },
            ];
            let w = crate::world::transform_pose(&self.pose, c);
            for a in 0..3 {
                lo_w[a] = lo_w[a].min(w[a]);
                hi_w[a] = hi_w[a].max(w[a]);
            }
        }
        (lo_w, hi_w)
    }
}

/// Inverse of an affine column-major pose, as three rows of (m, t).
pub fn inverse_rows(pose: &[f32; 16]) -> Option<[[f32; 4]; 3]> {
    let m = |r: usize, c: usize| pose[c * 4 + r];
    let det = m(0, 0) * (m(1, 1) * m(2, 2) - m(1, 2) * m(2, 1))
        - m(0, 1) * (m(1, 0) * m(2, 2) - m(1, 2) * m(2, 0))
        + m(0, 2) * (m(1, 0) * m(2, 1) - m(1, 1) * m(2, 0));
    if det.abs() < 1.0e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let mut r = [[0.0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            // cofactor of (j, i)
            let (a0, a1) = ((j + 1) % 3, (j + 2) % 3);
            let (b0, b1) = ((i + 1) % 3, (i + 2) % 3);
            r[i][j] = (m(a0, b0) * m(a1, b1) - m(a0, b1) * m(a1, b0)) * inv;
        }
    }
    for row in &mut r {
        row[3] = -(row[0] * m(0, 3) + row[1] * m(1, 3) + row[2] * m(2, 3));
    }
    Some(r)
}

/// World metres per object metre, taking the smallest stretch so a world step never
/// overshoots: 1 / the largest row norm of the inverse.
fn distance_scale(rows: &[[f32; 4]; 3]) -> f32 {
    // The inverse's largest singular value is at most its Frobenius-like row bound;
    // for uniform scale and rotation this is exact.
    let mut most = 0.0f32;
    for c in 0..3 {
        let n = (0..3).map(|r| rows[r][c] * rows[r][c]).sum::<f32>().sqrt();
        most = most.max(n);
    }
    for row in rows {
        let n = (row[0] * row[0] + row[1] * row[1] + row[2] * row[2]).sqrt();
        most = most.max(n);
    }
    if most > 0.0 {
        1.0 / most
    } else {
        1.0
    }
}

/// The instances that trace this frame.
pub fn live_instances(world: &crate::world::World) -> Vec<&FieldInstance> {
    world
        .fields
        .iter()
        .filter(|f| {
            f.object
                .and_then(|o| world.objects.get(o))
                .is_none_or(|o| !o.hidden)
        })
        .collect()
}

/// The packed field in its three parts: the header and instance records (they
/// change when an instance moves), the shared SDF data (it changes only when the set
/// of SDFs or their order does), and the emission table (one word per instance).
pub struct FieldParts {
    /// Header and records, words `0..FIELD_HEADER + n * FIELD_RECORD`.
    pub head: Vec<u32>,
    /// Brick tables and bricks; empty unless asked for.
    pub data: Vec<u32>,
    /// Length of `data` in words, filled or not.
    pub data_len: usize,
    /// Emission table, after the data (empty when nothing emits).
    pub emission: Vec<u32>,
    /// Changes when the buffer's layout changes: the instance count, the SDFs and
    /// their order, and whether an emission table exists. Equal layouts differ only
    /// in `head` and `emission`, so a move is a few records, not the whole buffer.
    pub layout: u64,
}

/// Pack the instances (and the SDFs they use, once each). Without `with_data` the
/// brick data is only measured, for a pose update of an unchanged layout.
pub fn field_parts(instances: &[&FieldInstance], with_data: bool) -> FieldParts {
    let f = |v: f32| v.to_bits();
    let mut head = vec![0u32; FIELD_HEADER];
    // Shared SDFs: (pointer, table word)
    let mut placed: Vec<(*const MeshSdf, u32)> = Vec::new();
    let mut data: Vec<u32> = Vec::new();
    let mut data_len = 0usize;
    let mut kept: Vec<(&FieldInstance, [[f32; 4]; 3])> = Vec::new();
    for inst in instances {
        if let Some(rows) = inverse_rows(&inst.pose) {
            kept.push((inst, rows));
        }
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    eat(kept.len() as u64);
    let data_at = FIELD_HEADER + kept.len() * FIELD_RECORD;
    for (inst, rows) in &kept {
        let ptr = Arc::as_ptr(&inst.sdf);
        let table = match placed.iter().find(|p| p.0 == ptr) {
            Some(p) => p.1,
            None => {
                let s = &inst.sdf;
                eat(ptr as usize as u64);
                eat(s.bricks.len() as u64);
                for a in 0..3 {
                    eat(u64::from(s.bricks_dims[a]));
                    eat(u64::from(s.origin[a].to_bits()));
                }
                eat(u64::from(s.voxel.to_bits()));
                let cells = (s.bricks_dims[0] * s.bricks_dims[1] * s.bricks_dims[2]) as usize;
                let table_at = (data_at + data_len) as u32;
                let table_start = data_len;
                data_len += cells;
                if with_data {
                    // Fill empty cells directly. Fine bricks replace their own entry below.
                    data.extend(s.coarse.iter().take(cells).copied().map(u32::from));
                    data.resize(data_len, u32::from(u8::MAX));
                }
                for (index, brick) in s.bricks.iter().enumerate() {
                    // A level field's brick ends with one albedo word.
                    let tail = usize::from(!s.brick_albedo.is_empty());
                    let words = brick.distances.len().div_ceil(4) + tail;
                    if with_data {
                        let d = s.bricks_dims;
                        let cell =
                            ((brick.at[2] * d[1] + brick.at[1]) * d[0] + brick.at[0]) as usize;
                        data[table_start + cell] = (data_at + data_len) as u32 + FIELD_BRICK_BIAS;
                        for chunk in brick.distances.chunks(4) {
                            let mut b = [0u8; 4];
                            b[..chunk.len()].copy_from_slice(chunk);
                            data.push(u32::from_le_bytes(b));
                        }
                        if let Some(a) = s.brick_albedo.get(index) {
                            data.push(u32::from_le_bytes([a[0], a[1], a[2], 0]));
                        }
                    }
                    data_len += words;
                }
                placed.push((ptr, table_at));
                table_at
            }
        };
        let s = &inst.sdf;
        let (lo, hi) = inst.world_bounds();
        let mut r = [0u32; FIELD_RECORD];
        for (i, row) in rows.iter().enumerate() {
            for c in 0..4 {
                r[i * 4 + c] = f(row[c]);
            }
        }
        r[12..15].copy_from_slice(&lo.map(f));
        r[15] = f(distance_scale(rows));
        r[16..19].copy_from_slice(&hi.map(f));
        let unorm = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        r[19] = unorm(inst.albedo[0])
            | unorm(inst.albedo[1]) << 8
            | unorm(inst.albedo[2]) << 16
            | if s.thin { 255 << 24 } else { 0 };
        r[20..23].copy_from_slice(&s.origin.map(f));
        r[23] = f(s.voxel);
        r[24..27].copy_from_slice(&s.bricks_dims);
        r[27] = table;
        r[28] = f(s.band);
        r[29] = f(s.coarse_band);
        r[31] = u32::from(s.thin) | if s.brick_albedo.is_empty() { 0 } else { 2 };
        head.extend_from_slice(&r);
    }
    debug_assert!(!with_data || data.len() == data_len);
    head[0] = kept.len() as u32;
    head[1] = FIELD_STEPS;
    // Word 3: half the thickness of the thickest thin shell, world metres
    // (mesh_field.glsl mf_skin, half a voxel as mf_eps has it).
    let skin = kept
        .iter()
        .filter(|(inst, _)| inst.sdf.thin)
        .map(|(inst, rows)| 0.5 * inst.sdf.voxel * distance_scale(rows))
        .fold(0.0f32, f32::max);
    head[3] = skin.to_bits();
    let mut emission = Vec::new();
    if kept
        .iter()
        .any(|(inst, _)| inst.emission.iter().any(|&e| e > 0.0))
    {
        head[2] = (data_at + data_len) as u32;
        emission.extend(kept.iter().map(|(inst, _)| pack_rgb9e5(inst.emission)));
    }
    eat(emission.len() as u64);
    FieldParts {
        head,
        data,
        data_len,
        emission,
        layout: h | 1,
    }
}

/// Pack the instances (and the SDFs they use, once each) into the word buffer.
pub fn field_words(instances: &[&FieldInstance]) -> Vec<u32> {
    let parts = field_parts(instances, true);
    let mut words = parts.head;
    words.extend_from_slice(&parts.data);
    words.extend_from_slice(&parts.emission);
    words
}

/// Words as little-endian bytes.
pub fn words_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Shared-exponent RGB, 9 bits each and a 5-bit exponent (the GLSL
/// `lighting_unpack_rgb9e5` reads it back).
pub fn pack_rgb9e5(rgb: [f32; 3]) -> u32 {
    const MAX: f32 = 65408.0;
    let c = rgb.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, MAX)
        } else {
            0.0
        }
    });
    let m = c[0].max(c[1]).max(c[2]);
    let mut e = (m.max(1.0e-30).log2().floor() as i32).max(-16) + 1;
    let mut scale = (9 - e) as f32;
    scale = scale.exp2();
    if (m * scale + 0.5).floor() >= 512.0 {
        e += 1;
        scale *= 0.5;
    }
    let q = c.map(|v| ((v * scale + 0.5).floor()).min(511.0) as u32);
    q[0] | q[1] << 9 | q[2] << 18 | ((e + 15) as u32) << 27
}

/// A CPU twin of the shader's distance lookup, for tests: world-space distance to
/// the instance's surface at `p` (trilinear over voxel centres, missing bricks at
/// the band).
pub fn instance_distance(inst: &FieldInstance, p: [f32; 3]) -> Option<f32> {
    let rows = inverse_rows(&inst.pose)?;
    let o: [f32; 3] = std::array::from_fn(|i| {
        rows[i][0] * p[0] + rows[i][1] * p[1] + rows[i][2] * p[2] + rows[i][3]
    });
    Some(object_distance(&inst.sdf, o) * distance_scale(&rows))
}

fn object_distance(s: &MeshSdf, p: [f32; 3]) -> f32 {
    let dims: [i32; 3] = std::array::from_fn(|a| (s.bricks_dims[a] as usize * BRICK) as i32);
    let g: [f32; 3] = std::array::from_fn(|a| (p[a] - s.origin[a]) / s.voxel - 0.5);
    let v0: [i32; 3] = std::array::from_fn(|a| g[a].floor() as i32);
    let fr: [f32; 3] = std::array::from_fn(|a| g[a] - v0[a] as f32);
    let voxel = |v: [i32; 3]| -> f32 {
        if (0..3).any(|a| v[a] < 0 || v[a] >= dims[a]) {
            return s.band;
        }
        let b: [u32; 3] = std::array::from_fn(|a| (v[a] as usize / BRICK) as u32);
        match s.bricks.iter().find(|k| k.at == b) {
            Some(brick) => {
                let l: [usize; 3] = std::array::from_fn(|a| v[a] as usize % BRICK);
                genos_bake::sdf_decode(
                    brick.distances[(l[2] * BRICK + l[1]) * BRICK + l[0]],
                    s.band,
                )
            }
            None => s.band,
        }
    };
    let mut d = 0.0;
    for k in 0..8 {
        let o = [k & 1, (k >> 1) & 1, (k >> 2) & 1];
        let w: f32 = (0..3)
            .map(|a| if o[a] == 1 { fr[a] } else { 1.0 - fr[a] })
            .product();
        d += w * voxel(std::array::from_fn(|a| v0[a] + o[a] as i32));
    }
    d
}

/// Changes when the traced instances change (added, moved, hidden). Never 0, so a
/// fresh GPU (key 0) writes the empty set once.
pub fn field_key(instances: &[&FieldInstance]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    eat(instances.len() as u64);
    for inst in instances {
        eat(Arc::as_ptr(&inst.sdf) as usize as u64);
        for v in inst.pose {
            eat(v.to_bits() as u64);
        }
        for v in inst.albedo.iter().chain(&inst.emission) {
            eat(v.to_bits() as u64);
        }
    }
    h | 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_bake::{bake, BakeMesh, BakeMode, BakeSettings};
    use genos_mesh::MeshTriangle;

    fn cube(h: f32) -> Vec<MeshTriangle> {
        let c = |i: usize| [0, 1, 2].map(|a| if i >> a & 1 == 1 { h } else { -h });
        let faces = [
            [1, 3, 7, 5],
            [0, 4, 6, 2],
            [2, 6, 7, 3],
            [0, 1, 5, 4],
            [4, 5, 7, 6],
            [0, 2, 3, 1],
        ];
        faces
            .iter()
            .flat_map(|f| {
                [
                    MeshTriangle::flat([c(f[0]), c(f[1]), c(f[2])], 0, false),
                    MeshTriangle::flat([c(f[0]), c(f[2]), c(f[3])], 0, false),
                ]
            })
            .collect()
    }

    fn cube_instance(pose: [f32; 16]) -> FieldInstance {
        let settings = BakeSettings {
            mode: BakeMode::OnLoad,
            cache_dir: std::env::temp_dir().join("genos-mesh-field-test"),
            ..BakeSettings::default()
        };
        let mesh = BakeMesh::plain("cube", cube(0.5), &[[0.5; 3]]);
        FieldInstance {
            sdf: Arc::new(bake(&mesh, &settings).sdf),
            pose,
            albedo: [0.5, 0.25, 1.0],
            emission: [0.0; 3],
            object: None,
        }
    }

    #[test]
    fn a_scaled_moved_cube_reads_back_its_world_distance() {
        // Scale 2 and move to (10, 1, -3): a 2 m cube centred there.
        let mut pose = crate::world::identity_pose();
        pose[0] = 2.0;
        pose[5] = 2.0;
        pose[10] = 2.0;
        pose[12] = 10.0;
        pose[13] = 1.0;
        pose[14] = -3.0;
        let inst = cube_instance(pose);
        let voxel = inst.sdf.voxel * 2.0;
        for (p, want) in [
            ([11.1, 1.2, -3.3], 0.1),
            ([10.9, 1.0, -3.0], -0.1),
            ([10.0, 2.05, -2.5], 0.05),
            ([10.3, 0.2, -3.95], -0.05),
        ] {
            let d = instance_distance(&inst, p).unwrap();
            assert!((d - want).abs() < voxel, "{p:?}: {d} vs {want}");
        }
        let (lo, hi) = inst.world_bounds();
        assert!(lo[0] < 9.0 && hi[0] > 11.0 && lo[1] < 0.0 && hi[1] > 2.0);
    }

    #[test]
    fn a_level_field_packs_its_shell_and_a_colour_word_in_each_brick() {
        // Two open sheets, red and blue, as one level field.
        let sheet = |x: f32, material: u32| {
            let c = [[x, 0.0, 0.0], [x, 2.0, 0.0], [x, 2.0, 2.0], [x, 0.0, 2.0]];
            [
                MeshTriangle::flat([c[0], c[1], c[2]], material, true),
                MeshTriangle::flat([c[0], c[2], c[3]], material, true),
            ]
        };
        let mut triangles = Vec::new();
        triangles.extend(sheet(0.0, 0));
        triangles.extend(sheet(1.5, 1));
        let mesh = BakeMesh::plain("sheets", triangles, &[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let settings = BakeSettings {
            mode: BakeMode::OnLoad,
            cache_dir: std::env::temp_dir()
                .join(format!("genos-mesh-field-level-{}", std::process::id())),
            ..BakeSettings::default()
        };
        let sdf = genos_bake::load_or_bake_level(&mesh, &settings).unwrap().sdf;
        std::fs::remove_dir_all(&settings.cache_dir).ok();
        assert!(sdf.thin && !sdf.brick_albedo.is_empty());
        let inst = FieldInstance {
            sdf: Arc::new(sdf),
            pose: crate::world::identity_pose(),
            albedo: [0.5; 3],
            emission: [0.0; 3],
            object: None,
        };
        let words = field_words(&[&inst]);
        // Header word 3: half the shell, half a voxel (mesh_field.glsl mf_skin).
        let skin = f32::from_bits(words[3]);
        assert!((skin - 0.5 * inst.sdf.voxel).abs() < 1.0e-6, "skin {skin}");
        // Record word 31: thin, and bricks carry a colour.
        assert_eq!(words[FIELD_HEADER + 31], 3);
        // Every stored brick is 128 distance words and then its colour.
        let table = words[FIELD_HEADER + 27] as usize;
        let dims = inst.sdf.bricks_dims;
        for (brick, colour) in inst.sdf.bricks.iter().zip(&inst.sdf.brick_albedo) {
            let cell = ((brick.at[2] * dims[1] + brick.at[1]) * dims[0] + brick.at[0]) as usize;
            let at = words[table + cell] as usize;
            assert!(at >= 256, "a stored brick has an address");
            let word = words[at - 256 + 128].to_le_bytes();
            assert_eq!([word[0], word[1], word[2]], *colour);
        }
    }

    #[test]
    fn every_coarse_distance_fits_beside_a_fine_brick_in_the_table() {
        let mut instance = cube_instance(crate::world::identity_pose());
        let sdf = Arc::make_mut(&mut instance.sdf);
        sdf.bricks_dims = [257, 1, 1];
        sdf.coarse = (0..=u8::MAX).chain([0]).collect();
        sdf.bricks.truncate(1);
        sdf.bricks[0].at = [256, 0, 0];
        let words = field_words(&[&instance]);
        let table = words[FIELD_HEADER + 27] as usize;
        for byte in 0..=u8::MAX {
            assert_eq!(words[table + usize::from(byte)], u32::from(byte));
        }
        let fine = words[table + 256] as usize - 256;
        assert_eq!(fine, table + 257);
        let bytes: Vec<_> = words[fine..].iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(bytes, instance.sdf.bricks[0].distances);
    }

    #[test]
    fn instances_share_one_copy_of_their_sdf() {
        let a = cube_instance(crate::world::identity_pose());
        let mut b = a.clone();
        b.pose[12] = 5.0;
        let one = field_words(&[&a]);
        let two = field_words(&[&a, &b]);
        assert_eq!(one[0], 1);
        assert_eq!(two[0], 2);
        // The second instance costs a record, not a second SDF.
        assert_eq!(two.len() - one.len(), FIELD_RECORD);
        // Every stored brick has a table entry pointing past the records.
        let base = FIELD_HEADER;
        let table = two[base + 27] as usize;
        let d = a.sdf.bricks_dims;
        let cells = (d[0] * d[1] * d[2]) as usize;
        let stored = two[table..table + cells]
            .iter()
            .filter(|w| **w > u32::from(u8::MAX))
            .count();
        assert_eq!(stored, a.sdf.bricks.len());
        assert_eq!(
            two[base + 27],
            two[base + FIELD_RECORD + 27],
            "shared table"
        );
        assert_eq!(two[base + 19] & 0xff, 128, "albedo red 0.5");
        assert_ne!(field_key(&[&a]), field_key(&[&a, &b]));
    }

    #[test]
    fn emission_packs_as_shared_exponent_rgb_in_a_table_after_the_data() {
        // 1.0 and 0.5 at exponent 1: mantissas 256 and 128.
        assert_eq!(pack_rgb9e5([1.0, 0.5, 0.0]), 256 | 128 << 9 | 16 << 27);
        assert_eq!(pack_rgb9e5([0.0; 3]), 0);
        let dark = cube_instance(crate::world::identity_pose());
        assert_eq!(
            field_words(&[&dark])[2],
            0,
            "no emissive instance, no table"
        );
        let mut lit = dark.clone();
        lit.emission = [1.0, 0.5, 0.0];
        let words = field_words(&[&dark, &lit]);
        let table = words[2] as usize;
        assert_eq!(table + 2, words.len());
        assert_eq!(&words[table..], &[0, pack_rgb9e5(lit.emission)]);
        assert_ne!(field_key(&[&dark]), field_key(&[&lit]));
    }

    #[test]
    fn inverse_rows_undo_the_pose() {
        let mut pose = crate::world::identity_pose();
        // 90 degrees about Y, scale 3, moved.
        pose[0] = 0.0;
        pose[2] = -3.0;
        pose[8] = 3.0;
        pose[10] = 0.0;
        pose[5] = 3.0;
        pose[12] = 1.0;
        pose[13] = 2.0;
        pose[14] = 3.0;
        let rows = inverse_rows(&pose).unwrap();
        let p = [0.3, -0.2, 0.7];
        let w = crate::world::transform_pose(&pose, p);
        let back: [f32; 3] = std::array::from_fn(|i| {
            rows[i][0] * w[0] + rows[i][1] * w[1] + rows[i][2] * w[2] + rows[i][3]
        });
        for a in 0..3 {
            assert!((back[a] - p[a]).abs() < 1e-5, "{back:?}");
        }
        assert!((distance_scale(&rows) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn a_moved_instance_keeps_the_layout_and_changes_only_its_record() {
        let ident = |x: f32| {
            let mut p = [0.0f32; 16];
            p[0] = 1.0;
            p[5] = 1.0;
            p[10] = 1.0;
            p[15] = 1.0;
            p[12] = x;
            p
        };
        let a = cube_instance(ident(0.0));
        let mut b = a.clone();
        b.pose = ident(2.0);
        let mut c = a.clone();
        c.pose = ident(4.0);
        let before = field_parts(&[&a, &b], true);
        let quick = field_parts(&[&a, &b], false);
        assert_eq!(quick.head, before.head);
        assert_eq!(quick.data_len, before.data.len());
        assert_eq!(quick.layout, before.layout);
        let moved = field_parts(&[&a, &c], false);
        assert_eq!(moved.layout, before.layout, "a move keeps the layout");
        assert_eq!(
            moved.head[..FIELD_HEADER + FIELD_RECORD],
            before.head[..FIELD_HEADER + FIELD_RECORD]
        );
        assert_ne!(
            moved.head[FIELD_HEADER + FIELD_RECORD..],
            before.head[FIELD_HEADER + FIELD_RECORD..]
        );
        // The full words of the moved set are the old data with the new records.
        let mut patched = moved.head.clone();
        patched.extend_from_slice(&before.data);
        assert_eq!(patched, field_words(&[&a, &c]));
        let one = field_parts(&[&a], false);
        assert_ne!(
            one.layout, before.layout,
            "a removed instance changes the layout"
        );
        let mut lit = c.clone();
        lit.emission = [1.0, 0.5, 0.0];
        assert_ne!(
            field_parts(&[&a, &lit], false).layout,
            before.layout,
            "an emission table changes the layout"
        );
    }
}
