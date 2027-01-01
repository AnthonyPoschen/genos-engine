//! Reusable part mesh generators and per-species assembly builders.

use super::{AssemblyInstance, AssemblyPartMesh, BoneDef, FoliageDensityKind, xyz};
use crate::procedural::Growth;
use genos_math::{Quat, Vec3};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, lo, hi] = self.0.to_le_bytes();
        f32::from(u16::from_le_bytes([lo, hi])) / 65536.0
    }
}

fn quat_array(q: Quat) -> [f32; 4] {
    [q.x, q.y, q.z, q.w]
}

fn quat_mul(a: Quat, b: Quat) -> Quat {
    Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
    .normalize()
}

fn quat_from_y_to(dir: Vec3) -> Quat {
    let d = dir.normalize();
    if d.length_squared() <= f32::MIN_POSITIVE {
        return Quat::IDENTITY;
    }
    let dot = Vec3::Y.dot(d);
    if dot > 0.9999 {
        return Quat::IDENTITY;
    }
    if dot < -0.9999 {
        return Quat::from_axis_angle(Vec3::X, PI);
    }
    Quat::from_axis_angle(Vec3::Y.cross(d), dot.clamp(-1.0, 1.0).acos())
}

fn radial(angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3::new(c, 0.0, s)
}

#[derive(Default)]
struct PartBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl PartBuilder {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3) {
        let n = (b - a).cross(c - a);
        let mag = n.length();
        if mag <= f32::MIN_POSITIVE {
            return;
        }
        let Ok(base) = u32::try_from(self.positions.len()) else {
            return;
        };
        let normal = xyz(n * (1.0 / mag));
        self.positions.extend([xyz(a), xyz(b), xyz(c)]);
        self.normals.extend([normal; 3]);
        self.indices.extend([base, base + 1, base + 2]);
    }

    fn finish(self, id: u32, name: &str, density: FoliageDensityKind) -> AssemblyPartMesh {
        AssemblyPartMesh {
            id,
            name: name.to_string(),
            density,
            positions: self.positions,
            normals: self.normals,
            indices: self.indices,
        }
    }
}

fn tapered_cylinder_part(
    id: u32,
    name: &str,
    bottom_r: f32,
    top_r: f32,
    sides: u8,
) -> AssemblyPartMesh {
    let sides = sides.max(3);
    let mut b = PartBuilder::default();
    for i in 0..sides {
        let d0 = radial(TAU * f32::from(i) / f32::from(sides));
        let d1 = radial(TAU * f32::from((i + 1) % sides) / f32::from(sides));
        let (b0, b1) = (d0 * bottom_r, d1 * bottom_r);
        let (t0, t1) = (Vec3::Y + d0 * top_r, Vec3::Y + d1 * top_r);
        b.tri(b0, b1, t1);
        b.tri(b0, t1, t0);
        b.tri(Vec3::ZERO, b1, b0);
        b.tri(Vec3::Y, t0, t1);
    }
    b.finish(id, name, FoliageDensityKind::Wood)
}

fn leaf_cluster_part(
    id: u32,
    name: &str,
    blades: u8,
    radius: f32,
    height: f32,
) -> AssemblyPartMesh {
    let mut b = PartBuilder::default();
    for i in 0..blades {
        let out = radial(f32::from(i) * 2.399_963_1);
        let wing = out.cross(Vec3::Y) * (radius * 0.32);
        let base = Vec3::Y * (f32::from(i) / f32::from(blades.max(1)) * height * 0.5);
        let mid = base + out * (radius * 0.55) + Vec3::Y * (height * 0.35);
        let tip = base + out * radius + Vec3::Y * (height * 0.18);
        b.tri(base, mid - wing, mid + wing);
        b.tri(mid - wing, mid + wing, tip);
    }
    b.finish(id, name, FoliageDensityKind::Leaf)
}

fn needle_spray_part(id: u32, name: &str) -> AssemblyPartMesh {
    let mut b = PartBuilder::default();
    let wing = Vec3::new(0.0, 0.004, 0.008);
    for i in 0..8u8 {
        let t = (f32::from(i) + 0.5) / 8.0;
        let origin = Vec3::Y * (t * 0.14);
        let flare = (1.0 - 0.45 * t) * 0.042;
        for sign in [-1.0_f32, 1.0_f32] {
            let tip = origin + Vec3::new(sign * flare, 0.026, 0.012 * sign * (1.0 - t));
            b.tri(origin - wing, origin + wing, tip);
        }
    }
    b.finish(id, name, FoliageDensityKind::Leaf)
}

fn grass_blade_part(id: u32, name: &str) -> AssemblyPartMesh {
    let mut b = PartBuilder::default();
    let row = |t: f32| {
        let center = Vec3::new(0.18 * t * t, t - 0.14 * t * t * t, 0.0);
        let half_w = 0.018 * (1.0 - 0.85 * t * t);
        (center - Vec3::Z * half_w, center + Vec3::Z * half_w)
    };
    for step in 0..4u8 {
        let (a0, a1) = row(f32::from(step) * 0.25);
        let (p0, p1) = row(f32::from(step + 1) * 0.25);
        b.tri(a0, a1, p0);
        if step < 3 {
            b.tri(p0, a1, p1);
        }
    }
    b.finish(id, name, FoliageDensityKind::Leaf)
}

fn trunk_bone_for_level(level: f32) -> u16 {
    if level < 0.28 {
        0
    } else if level < 0.56 {
        1
    } else if level < 0.82 {
        2
    } else {
        3
    }
}

fn add_trunk_bones(
    growth: Growth,
    lean: Vec3,
    trunk_part_id: u32,
    bone_defs: &mut Vec<BoneDef>,
    instances: &mut Vec<AssemblyInstance>,
) {
    let stops = [0.0_f32, 0.28, 0.56, 0.82, 1.0];
    let stem_at = |t: f32| growth.stem(Vec3::Y * t + lean * (t * t));
    for seg in 0..4u16 {
        let idx = usize::from(seg);
        let a = stem_at(stops[idx]);
        let delta = stem_at(stops[idx + 1]) - a;
        let seg_length = delta.length().max(0.01);
        let radius_scale = 1.0 - 0.65 * stops[idx];
        bone_defs.push(BoneDef {
            parent: seg.checked_sub(1),
            rest_position: a,
        });
        instances.push(AssemblyInstance {
            part_id: trunk_part_id,
            bone_index: seg,
            position: xyz(a),
            rotation: quat_array(quat_from_y_to(delta)),
            scale: [radius_scale, seg_length, radius_scale],
        });
    }
}

pub(super) fn build_fir(
    seed: u32,
    growth: Growth,
) -> (Vec<AssemblyPartMesh>, Vec<AssemblyInstance>, Vec<BoneDef>) {
    let mut rng = Rng(seed);
    let parts = vec![
        tapered_cylinder_part(0, "fir_trunk", 0.024, 0.012, 8),
        tapered_cylinder_part(1, "fir_bough", 0.012, 0.003, 6),
        needle_spray_part(2, "fir_needle_spray"),
    ];
    let lean = radial(rng.next() * TAU) * (0.012 + 0.03 * rng.next());
    let (mut bone_defs, mut instances) = (Vec::new(), Vec::new());
    add_trunk_bones(growth, lean, 0, &mut bone_defs, &mut instances);

    let (phase, skirt) = (rng.next() * TAU, 0.16 + 0.14 * rng.next());
    let limb_cap = growth.branches.min(16);
    let stem_at = |t: f32| growth.stem(Vec3::Y * t + lean * (t * t));
    for b in 0..limb_cap {
        let level = skirt + (0.94 - skirt) * ((f32::from(b) + 0.5) / f32::from(limb_cap));
        bone_defs.push(BoneDef {
            parent: Some(trunk_bone_for_level(level)),
            rest_position: stem_at(level),
        });
    }
    for i in 0..growth.branches {
        let height = (f32::from(i) + rng.next() * 0.6) / f32::from(growth.branches);
        let level = skirt + (0.95 - skirt) * height;
        let age = 1.0 - height;
        let reach = (0.05 + 0.22 * age.powf(0.75)) * (0.7 + 0.4 * rng.next()) * growth.spread;
        let angle = phase + f32::from(i) * 2.40 + rng.next() * 0.5;
        let dir = (radial(angle) + Vec3::Y * (0.28 - age * 0.42 + growth.lift)).normalize();
        let rot = quat_from_y_to(dir);
        let base = stem_at(level);
        let bone_index = 4 + u16::from(i % limb_cap);
        let girth = 0.6 + 0.6 * age;
        instances.push(AssemblyInstance {
            part_id: 1,
            bone_index,
            position: xyz(base),
            rotation: quat_array(rot),
            scale: [girth, reach, girth],
        });
        for s_idx in 0..2u8 {
            let along = 0.42 + 0.45 * f32::from(s_idx);
            let spin = Quat::from_axis_angle(Vec3::Y, f32::from(s_idx) * 2.1 + rng.next());
            let s = 0.75 + 1.65 * reach;
            instances.push(AssemblyInstance {
                part_id: 2,
                bone_index,
                position: xyz(base + dir * (reach * along)),
                rotation: quat_array(quat_mul(rot, spin)),
                scale: [s, s, s],
            });
        }
    }
    (parts, instances, bone_defs)
}

pub(super) fn build_broadleaf(
    seed: u32,
    growth: Growth,
) -> (Vec<AssemblyPartMesh>, Vec<AssemblyInstance>, Vec<BoneDef>) {
    let mut rng = Rng(seed);
    let parts = vec![
        tapered_cylinder_part(0, "broadleaf_trunk", 0.026, 0.014, 8),
        tapered_cylinder_part(1, "broadleaf_branch", 0.011, 0.003, 6),
        leaf_cluster_part(2, "broadleaf_leaf_cluster", 7, 0.085, 0.065),
    ];
    let lean = radial(rng.next() * TAU) * (0.01 + 0.02 * rng.next());
    let (mut bone_defs, mut instances) = (Vec::new(), Vec::new());
    add_trunk_bones(growth, lean, 0, &mut bone_defs, &mut instances);

    let phase = rng.next() * TAU;
    let stem_at = |t: f32| growth.stem(Vec3::Y * t + lean * (t * t));
    let limb_cap = growth.branches.min(18);
    let denom = f32::from(growth.branches.saturating_sub(1).max(1));
    for i in 0..growth.branches {
        let tier = f32::from(i) / denom;
        let level = 0.24 + 0.66 * tier;
        let base = stem_at(level);
        let angle = phase + f32::from(i) * 2.4 + rng.next() * 0.44;
        let spread =
            0.22 * (1.0 - tier.powi(3) * 0.85) * (0.78 + 0.4 * rng.next()) * growth.spread;
        let rise = (0.18 - 0.10 * tier) * (0.8 + 0.3 * rng.next()) + spread * growth.lift;
        let delta = radial(angle) * spread + Vec3::Y * rise;
        let limb_length = delta.length().max(0.04);
        let dir = delta * (1.0 / limb_length);
        let rot = quat_from_y_to(dir);
        let bone_index = if i < limb_cap {
            let idx = u16::try_from(bone_defs.len()).unwrap_or(u16::MAX);
            bone_defs.push(BoneDef {
                parent: Some(trunk_bone_for_level(level).max(1)),
                rest_position: base,
            });
            idx
        } else {
            4 + u16::from(i % limb_cap)
        };
        let girth = 1.0 - 0.55 * tier;
        instances.push(AssemblyInstance {
            part_id: 1,
            bone_index,
            position: xyz(base),
            rotation: quat_array(rot),
            scale: [girth, limb_length, girth],
        });
        for c in 0..3u8 {
            let t = 0.45 + 0.26 * f32::from(c);
            let spin = Quat::from_axis_angle(Vec3::Y, angle + f32::from(c) * 2.09);
            let s = 0.85 + 0.35 * rng.next();
            instances.push(AssemblyInstance {
                part_id: 2,
                bone_index,
                position: xyz(base + dir * (limb_length * t)),
                rotation: quat_array(quat_mul(rot, spin)),
                scale: [s, s, s],
            });
        }
    }
    (parts, instances, bone_defs)
}

pub(super) fn build_shrub(
    seed: u32,
    growth: Growth,
) -> (Vec<AssemblyPartMesh>, Vec<AssemblyInstance>, Vec<BoneDef>) {
    let mut rng = Rng(seed);
    let parts = vec![
        tapered_cylinder_part(0, "shrub_stem", 0.015, 0.004, 6),
        leaf_cluster_part(1, "shrub_leaf_cluster", 6, 0.11, 0.085),
    ];
    let mut bone_defs = vec![BoneDef {
        parent: None,
        rest_position: Vec3::ZERO,
    }];
    let mut instances = Vec::new();
    let phase = rng.next() * TAU;
    let stem_cap = growth.branches.min(12);
    let denom = f32::from(growth.branches.saturating_sub(1).max(1));
    for i in 0..growth.branches {
        let tier = f32::from(i) / denom;
        let angle = phase + f32::from(i) * 2.4 + rng.next() * 0.4;
        let reach = 0.34 * (1.0 - tier * 0.65) * (0.78 + 0.4 * rng.next()) * growth.spread;
        let rise = (0.30 + 0.42 * tier) * (0.8 + 0.3 * rng.next()) + reach * growth.lift;
        let tip = growth.stem(radial(angle) * reach + Vec3::Y * rise);
        let stem_length = tip.length().max(0.05);
        let dir = tip * (1.0 / stem_length);
        let rot = quat_from_y_to(dir);
        let bone_index = if i < stem_cap {
            let idx = u16::try_from(bone_defs.len()).unwrap_or(u16::MAX);
            bone_defs.push(BoneDef {
                parent: Some(0),
                rest_position: Vec3::ZERO,
            });
            idx
        } else {
            1 + u16::from(i % stem_cap)
        };
        instances.push(AssemblyInstance {
            part_id: 0,
            bone_index,
            position: xyz(Vec3::ZERO),
            rotation: quat_array(rot),
            scale: [1.0, stem_length, 1.0],
        });
        for c in 0..3u8 {
            let t = 0.42 + 0.28 * f32::from(c);
            let spin = Quat::from_axis_angle(Vec3::Y, angle + f32::from(c) * 2.1);
            let s = 0.85 + 0.35 * rng.next();
            instances.push(AssemblyInstance {
                part_id: 1,
                bone_index,
                position: xyz(dir * (stem_length * t)),
                rotation: quat_array(quat_mul(rot, spin)),
                scale: [s, s, s],
            });
        }
    }
    (parts, instances, bone_defs)
}

pub(super) fn build_grass(
    seed: u32,
    growth: Growth,
) -> (Vec<AssemblyPartMesh>, Vec<AssemblyInstance>, Vec<BoneDef>) {
    let mut rng = Rng(seed);
    let parts = vec![grass_blade_part(0, "grass_blade")];
    let mut bone_defs = vec![BoneDef {
        parent: None,
        rest_position: Vec3::ZERO,
    }];
    for sector in 0..4u8 {
        bone_defs.push(BoneDef {
            parent: Some(0),
            rest_position: radial(TAU * f32::from(sector) / 4.0) * 0.08,
        });
    }
    let mut instances = Vec::with_capacity(usize::from(growth.branches));
    for i in 0..growth.branches {
        let angle = 2.4 * f32::from(i) + 0.6 * rng.next();
        let origin = radial(angle) * (0.22 * rng.next() * growth.spread);
        let height = 0.55 + 0.55 * rng.next();
        let width = 0.8 + 0.6 * rng.next();
        let tilt = (0.18 + 0.35 * rng.next()) * growth.spread;
        let dir = (Vec3::Y + radial(angle) * tilt).normalize();
        let orientation = quat_mul(quat_from_y_to(dir), Quat::from_axis_angle(Vec3::Y, angle));
        instances.push(AssemblyInstance {
            part_id: 0,
            bone_index: 1 + u16::from(i % 4),
            position: xyz(origin),
            rotation: quat_array(orientation),
            scale: [width, height, width],
        });
    }
    (parts, instances, bone_defs)
}
