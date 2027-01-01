//! Clip only the affected placement. Keep the pristine mesh for a course reset.
use genos_math::{Mat4, Vec3};
use genos_render::DrawKind;
use genos_terrain::collision::Obstacles;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Cuts(BTreeMap<usize, (DrawKind, Vec<(Vec3, Vec3, Vec3, f32)>)>);

impl Cuts {
    pub(super) fn apply(
        &mut self,
        index: usize,
        kind: &mut DrawKind,
        obs: &Obstacles,
        structure: &str,
        panel: &str,
    ) {
        let slots = obs.sheet_slots(structure, panel);
        if slots.is_empty() {
            if let Some((original, _)) = self.0.remove(&index) {
                *kind = original;
            }
            return;
        }
        let saved = self
            .0
            .entry(index)
            .or_insert_with(|| (kind.clone(), vec![]));
        if !slots.starts_with(&saved.1) {
            *kind = saved.0.clone();
            saved.1.clear();
        }
        let count = saved.1.len();
        if count == slots.len() {
            return;
        }
        for &(a, b, n, r) in &slots[count..] {
            clip(kind, a, b, n, r);
        }
        saved.1 = slots;
    }
}

#[derive(Clone, Copy)]
struct Corner {
    point: [f32; 3],
    world: Vec3,
    normal: [f32; 3],
    uv: [f32; 2],
    tint: [f32; 3],
}

fn mix<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Corner {
    fn between(self, b: Self, t: f32) -> Self {
        Self {
            point: mix(self.point, b.point, t),
            world: self.world + (b.world - self.world) * t,
            normal: mix(self.normal, b.normal, t),
            uv: mix(self.uv, b.uv, t),
            tint: mix(self.tint, b.tint, t),
        }
    }
}

fn clip(mesh: &mut DrawKind, a: Vec3, b: Vec3, n: Vec3, r: f32) {
    let DrawKind::Mesh {
        vertices,
        normals,
        texcoords,
        colors,
        pose,
        ..
    } = mesh
    else {
        return;
    };
    let pose = Mat4 { cols: *pose };
    let u = if (b - a).length_squared() > 1e-10 {
        (b - a).normalize()
    } else {
        n.cross(if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y })
            .normalize()
    };
    let v = n.cross(u);
    let planes: [_; 12] = std::array::from_fn(|i| {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 12.).sin_cos();
        let d = u * c + v * s;
        (d, r + d.dot(b - a).max(0.))
    });
    let mut out = Vec::with_capacity(vertices.len());
    let mut changed = false;
    for base in (0..vertices.len()).step_by(3) {
        let tri: [_; 3] = std::array::from_fn(|i| {
            let j = base + i;
            let [x, y, z] = vertices[j];
            Corner {
                point: vertices[j],
                world: pose.transform_point(Vec3::new(x, y, z)),
                normal: normals.get(j).copied().unwrap_or_default(),
                uv: texcoords.get(j).copied().unwrap_or_default(),
                tint: colors.get(j).copied().unwrap_or_default(),
            }
        });
        // Separating axes of the projected triangle and the rounded slot.
        if planes
            .iter()
            .any(|&(d, h)| tri.iter().all(|p| d.dot(p.world - a) >= h))
            || (0..3).any(|i| {
                let p = tri[i].world;
                let d = n.cross(tri[(i + 1) % 3].world - p);
                let away = d * d.dot(tri[(i + 2) % 3].world - p).signum();
                away.dot(a - p).max(away.dot(b - p)) < -r * 1.04 * away.length()
            })
        {
            out.extend(tri);
            continue;
        }
        changed = true;
        let mut inside = tri.to_vec();
        for (d, h) in planes {
            let Some(&last) = inside.last() else {
                break;
            };
            let mut prev = last;
            let mut next = Vec::new();
            let mut outside = Vec::new();
            for cur in inside {
                let x = d.dot(prev.world - a) - h;
                let y = d.dot(cur.world - a) - h;
                if (x > 0.) != (y > 0.) {
                    let edge = prev.between(cur, x / (x - y));
                    next.push(edge);
                    outside.push(edge);
                }
                if y > 0. {
                    outside.push(cur);
                } else {
                    next.push(cur);
                }
                prev = cur;
            }
            for i in 2..outside.len() {
                out.extend([outside[0], outside[i - 1], outside[i]]);
            }
            inside = next;
        }
    }
    if changed {
        *vertices = std::sync::Arc::new(out.iter().map(|p| p.point).collect());
        if !normals.is_empty() {
            *normals = std::sync::Arc::new(out.iter().map(|p| p.normal).collect());
        }
        if !texcoords.is_empty() {
            *texcoords = std::sync::Arc::new(out.iter().map(|p| p.uv).collect());
        }
        if !colors.is_empty() {
            *colors = std::sync::Arc::new(out.iter().map(|p| p.tint).collect());
        }
    }
}
