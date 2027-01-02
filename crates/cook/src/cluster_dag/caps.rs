use std::collections::HashMap;

use super::{dist_sq, quantize_pos, MergedGroup};

fn diagonal(group: &MergedGroup, center: usize, edges: &[[usize; 2]], step: f32) -> Option<usize> {
    let [first, second] = *edges.first()?;
    let next = |v| edges.iter().find(|e| e[0] == v).map(|e| e[1]);
    let third = next(second)?;
    let fourth = next(third)?;
    let ring = [first, second, third, fourth];
    if next(fourth)? != first || ring.iter().enumerate().any(|(i, v)| ring[..i].contains(v)) {
        return None;
    }
    for [a, b] in [[first, third], [second, fourth]] {
        let midpoint =
            std::array::from_fn(|i| f32::midpoint(group.positions[a][i], group.positions[b][i]));
        if dist_sq(midpoint, group.positions[center]) > (0.25 * step).powi(2) {
            continue;
        }
        let linear_normal = (0..3).all(|i| {
            (f32::midpoint(group.normals[a][i], group.normals[b][i]) - group.normals[center][i])
                .abs()
                <= 1e-6
        });
        let linear_uv = (0..2).all(|i| {
            (f32::midpoint(group.uvs[a][i], group.uvs[b][i]) - group.uvs[center][i]).abs() <= 2e-6
        });
        if linear_normal && linear_uv {
            return Some(a);
        }
    }
    None
}

pub(super) fn simplify(group: &MergedGroup, origin: [f32; 3], step: f32) -> Vec<u32> {
    let mut incidents = vec![Vec::new(); group.positions.len()];
    let mut locked = group.locks.clone();
    let mut positions = HashMap::new();
    for (i, &p) in group.positions.iter().enumerate() {
        if let Some(other) = positions.insert(quantize_pos(p, origin, step), i) {
            locked[i] = true;
            locked[other] = true;
        }
    }
    for tri in group.indices.as_chunks::<3>().0 {
        let face = tri.map(|i| usize::try_from(i).unwrap_or_default());
        if face[0] == face[1] || face[1] == face[2] || face[2] == face[0] {
            return Vec::new();
        }
        for i in 0..3 {
            incidents[face[i]].push([face[(i + 1) % 3], face[(i + 2) % 3]]);
        }
    }
    let mut remap: Vec<_> = (0..group.positions.len())
        .map(|i| u32::try_from(i).unwrap_or_default())
        .collect();
    for (center, edges) in incidents.iter().enumerate() {
        if locked[center] || edges.len() != 4 {
            continue;
        }
        if let Some(target) = diagonal(group, center, edges, step) {
            remap[center] = remap[target];
            for &v in edges.iter().flatten() {
                locked[v] = true;
            }
        }
    }
    let mut indices = Vec::with_capacity(group.indices.len());
    for tri in group.indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| remap[usize::try_from(i).unwrap_or_default()]);
        if a != b && b != c && c != a {
            indices.extend_from_slice(&[a, b, c]);
        }
    }
    indices
}
