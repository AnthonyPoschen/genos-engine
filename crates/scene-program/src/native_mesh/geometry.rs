//! The same triangulation, normals and skin weights for every native draw.
use genos_render::Bounds;
use genos_scene::{MeshSnapshot, PreviewMaterial};

/// cos 55°: `genos_meshkernel::shade::HARD_EDGE_DEGREES`, the hard-edge rule the
/// mesh bake and the game draw share, so a baked normal map lights as baked.
const SMOOTH_COS: f32 = 0.573_576_45;
pub struct Triangulated {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub texcoords: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 3]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

fn snapshot_has_uvs(snapshot: &MeshSnapshot) -> bool {
    !snapshot.face_uvs.is_empty()
        && snapshot.face_uvs.len() == snapshot.faces.len()
        && snapshot
            .faces
            .iter()
            .zip(&snapshot.face_uvs)
            .all(|(face, uvs)| uvs.len() == face.len())
}

fn push_tri(
    out: &mut Triangulated,
    tri_pos: [[f32; 3]; 3],
    tri_norm: [[f32; 3]; 3],
    tri_uv: Option<[[f32; 2]; 3]>,
    face_color: Option<[f32; 3]>,
    tri_skin: Option<[([u16; 4], [f32; 4]); 3]>,
) {
    let edge1 = sub(tri_pos[1], tri_pos[0]);
    let edge2 = sub(tri_pos[2], tri_pos[0]);
    if length_sq(cross(edge1, edge2)) <= 1.0e-18 {
        return;
    }
    let shift_u = tri_uv.map_or(0.0, |uvs| {
        let min_u = uvs[0][0].min(uvs[1][0]).min(uvs[2][0]);
        if min_u < 0.0 {
            (-min_u).ceil()
        } else {
            0.0
        }
    });
    for slot in 0..3 {
        out.vertices.push(tri_pos[slot]);
        out.normals.push(tri_norm[slot]);
        if let Some(uvs) = tri_uv {
            out.texcoords.push([uvs[slot][0] + shift_u, uvs[slot][1]]);
        }
        if let Some(color) = face_color {
            out.colors.push(color);
        }
        if let Some(skin) = tri_skin {
            out.joints.push(skin[slot].0);
            out.weights.push(skin[slot].1);
        }
    }
}

fn skin_at(snapshot: &MeshSnapshot, idx: usize) -> ([u16; 4], [f32; 4]) {
    snapshot.skin_influences.get(idx).copied().unwrap_or(([0; 4], [0.0; 4]))
}

#[must_use]
pub fn triangulate_snapshot(snapshot: &MeshSnapshot, positions: &[[f32; 3]], material: PreviewMaterial, gpu_skinned: bool) -> Triangulated {
    let face_normals = compute_face_normals(snapshot, positions);
    let vertex_faces = build_vertex_faces(snapshot, positions, &face_normals);
    let has_uvs = snapshot_has_uvs(snapshot);
    let has_colors = snapshot.face_colors.iter().any(Option::is_some);
    let est = snapshot.faces.len().saturating_mul(6);
    let mut out = Triangulated {
        vertices: Vec::with_capacity(est),
        normals: Vec::with_capacity(est),
        texcoords: if has_uvs { Vec::with_capacity(est) } else { Vec::new() },
        colors: if has_colors { Vec::with_capacity(est) } else { Vec::new() },
        joints: if gpu_skinned { Vec::with_capacity(est) } else { Vec::new() },
        weights: if gpu_skinned { Vec::with_capacity(est) } else { Vec::new() },
    };
    let mut poly_points: Vec<[f64; 3]> = Vec::new();
    let mut poly_normals: Vec<[f32; 3]> = Vec::new();
    for (face_index, face) in snapshot.faces.iter().enumerate() {
        let len = face.len();
        if len < 3 {
            continue;
        }
        let face_normal = face_normals[face_index];
        let face_color = has_colors.then(|| snapshot.face_colors.get(face_index).copied().flatten().unwrap_or(material.base));
        let face_uvs = has_uvs.then(|| snapshot.face_uvs.get(face_index)).flatten();
        if len == 3 || len == 4 {
            let (mut pos_buf, mut norm_buf, mut idx_buf) = ([[0.0_f32; 3]; 4], [[0.0_f32; 3]; 4], [0_usize; 4]);
            let valid = (0..len).all(|k| {
                let Some((idx, &p)) = usize::try_from(face[k]).ok().and_then(|i| Some((i, positions.get(i)?))) else {
                    return false;
                };
                idx_buf[k] = idx;
                pos_buf[k] = p;
                norm_buf[k] = smooth_normal(&vertex_faces, idx, face_normal);
                true
            });
            if !valid {
                continue;
            }
            let tris: &[[usize; 3]] = if len == 3 { &[[0, 1, 2]] } else { &[[0, 1, 2], [0, 2, 3]] };
            for &[a, b, c] in tris {
                let tri_uv = face_uvs.map(|uvs| [uvs[a], uvs[b], uvs[c]]);
                let tri_skin = gpu_skinned.then(|| {
                    [
                        skin_at(snapshot, idx_buf[a]),
                        skin_at(snapshot, idx_buf[b]),
                        skin_at(snapshot, idx_buf[c]),
                    ]
                });
                push_tri(
                    &mut out,
                    [pos_buf[a], pos_buf[b], pos_buf[c]],
                    [norm_buf[a], norm_buf[b], norm_buf[c]],
                    tri_uv,
                    face_color,
                    tri_skin,
                );
            }
            continue;
        }
        poly_points.clear();
        poly_normals.clear();
        if face.iter().any(|&corner| {
            let Some((idx, &p)) = usize::try_from(corner).ok().and_then(|i| Some((i, positions.get(i)?))) else {
                return true;
            };
            poly_points.push([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
            poly_normals.push(smooth_normal(&vertex_faces, idx, face_normal));
            false
        }) {
            continue;
        }
        for [a, b, c] in genos_workbench::triangulate(&poly_points) {
            let tri_idx = [a, b, c].map(|k| usize::try_from(face[k]).unwrap_or(0));
            let tri_pos = tri_idx.map(|i| positions[i]);
            let tri_uv = face_uvs.map(|uvs| [uvs[a], uvs[b], uvs[c]]);
            let tri_skin = gpu_skinned.then(|| tri_idx.map(|i| skin_at(snapshot, i)));
            push_tri(
                &mut out,
                tri_pos,
                [poly_normals[a], poly_normals[b], poly_normals[c]],
                tri_uv,
                face_color,
                tri_skin,
            );
        }
    }
    out
}

fn compute_face_normals(snapshot: &MeshSnapshot, positions: &[[f32; 3]]) -> Vec<[f32; 3]> {
    snapshot
        .faces
        .iter()
        .map(|face| {
            let mut sum = [0.0_f32; 3];
            let count = face.len();
            if count < 3 {
                return [0.0, 1.0, 0.0];
            }
            for i in 0..count {
                let (Some(ai), Some(bi)) = (usize::try_from(face[i]).ok(), usize::try_from(face[(i + 1) % count]).ok()) else {
                    return [0.0, 1.0, 0.0];
                };
                let (Some(a), Some(b)) = (positions.get(ai), positions.get(bi)) else {
                    return [0.0, 1.0, 0.0];
                };
                sum[0] += (a[1] - b[1]) * (a[2] + b[2]);
                sum[1] += (a[2] - b[2]) * (a[0] + b[0]);
                sum[2] += (a[0] - b[0]) * (a[1] + b[1]);
            }
            normalize_or(sum, [0.0, 1.0, 0.0])
        })
        .collect()
}

fn build_vertex_faces(snapshot: &MeshSnapshot, positions: &[[f32; 3]], face_normals: &[[f32; 3]]) -> Vec<Vec<([f32; 3], f32)>> {
    let mut table = vec![Vec::new(); positions.len()];
    for (face_index, face) in snapshot.faces.iter().enumerate() {
        let count = face.len();
        if count < 3 {
            continue;
        }
        let normal = face_normals[face_index];
        for i in 0..count {
            let (Some(pi), Some(ci), Some(ni)) = (
                usize::try_from(face[(i + count - 1) % count]).ok(),
                usize::try_from(face[i]).ok(),
                usize::try_from(face[(i + 1) % count]).ok(),
            ) else {
                continue;
            };
            let (Some(prev), Some(curr), Some(next)) = (positions.get(pi), positions.get(ci), positions.get(ni)) else {
                continue;
            };
            let e0 = normalize_or(sub(*prev, *curr), [1.0, 0.0, 0.0]);
            let e1 = normalize_or(sub(*next, *curr), [0.0, 1.0, 0.0]);
            let angle = dot(e0, e1).clamp(-1.0, 1.0).acos().max(1.0e-4);
            table[ci].push((normal, angle));
        }
    }
    table
}

fn smooth_normal(vertex_faces: &[Vec<([f32; 3], f32)>], vertex: usize, face_normal: [f32; 3]) -> [f32; 3] {
    let Some(entries) = vertex_faces.get(vertex) else {
        return face_normal;
    };
    let mut sum = [0.0_f32; 3];
    for &(other_normal, weight) in entries {
        if dot(face_normal, other_normal) >= SMOOTH_COS {
            sum[0] += other_normal[0] * weight;
            sum[1] += other_normal[1] * weight;
            sum[2] += other_normal[2] * weight;
        }
    }
    normalize_or(sum, face_normal)
}

pub(super) fn bounds_of(positions: &[[f32; 3]]) -> Bounds {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for p in positions {
        for axis in 0..3 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    }
    Bounds {
        center: [
            f32::midpoint(low[0], high[0]),
            f32::midpoint(low[1], high[1]),
            f32::midpoint(low[2], high[2]),
        ],
        half: [
            ((high[0] - low[0]) * 0.5).max(1.0e-3),
            ((high[1] - low[1]) * 0.5).max(1.0e-3),
            ((high[2] - low[2]) * 0.5).max(1.0e-3),
        ],
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn length_sq(v: [f32; 3]) -> f32 {
    dot(v, v)
}

fn normalize_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len = length_sq(v).sqrt();
    if len > 1.0e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}
