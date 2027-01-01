//! Refine a new primitive before it gets part IDs, selections or UVs.
//! Split both sides of an edge together. Only flip diagonals inside flat patches.

use crate::junk::smallest_angle;
use crate::region_remesh::{edge_map, normal};
use crate::vec3::{dot, length, lerp, sub, unit, V3};
use crate::Mesh;
use std::collections::{BTreeMap, BTreeSet};

type Points = BTreeMap<u64, V3>;
type Tri = [u64; 3];

fn angle(points: &Points, tri: Tri) -> f64 {
    smallest_angle(tri.map(|v| points[&v]))
}

/// Orient each incident triangle with the shared edge first.
fn along(mut tri: Tri, edge: [u64; 2]) -> Tri {
    let opposite = tri.iter().position(|v| !edge.contains(v)).unwrap_or(2);
    tri.rotate_left((opposite + 1) % 3);
    tri
}

fn flat(points: &Points, first: Tri, second: Tri) -> bool {
    let normals = [first, second].map(|t| unit(normal(points, t)));
    matches!(normals, [Some(a), Some(b)] if dot(a, b) > 1.0 - 1e-12)
}

fn flip(points: &Points, tris: &mut [Tri], limit: f64) -> bool {
    let edges = edge_map(tris);
    let mut changed = BTreeSet::new();
    for (&edge, pair) in &edges {
        let &[i, j] = pair.as_slice() else { continue };
        if changed.contains(&i) || changed.contains(&j) {
            continue;
        }
        let old = angle(points, tris[i]).min(angle(points, tris[j]));
        if old >= limit || !flat(points, tris[i], tris[j]) {
            continue;
        }
        let [start, end, left] = along(tris[i], edge);
        let right = along(tris[j], edge)[2];
        let next = [[left, start, right], [left, right, end]];
        let axis = normal(points, tris[i]);
        if !edges.contains_key(&[left.min(right), left.max(right)])
            && next
                .iter()
                .all(|&t| dot(normal(points, t), axis) > 0.0 && angle(points, t) > old + 1e-8)
        {
            [tris[i], tris[j]] = next;
            changed.extend([i, j]);
        }
    }
    !changed.is_empty()
}

fn split(points: &mut Points, tris: &mut Vec<Tri>, limit: f64, budget: usize) -> Result<bool, String> {
    let edges = edge_map(tris);
    let mut choices = BTreeMap::new();
    for &tri in tris.iter() {
        if angle(points, tri) >= limit {
            continue;
        }
        // Prefer a nearby crease over a slightly longer diagonal. Splitting
        // only the diagonals of a thin strip keeps creating thin triangles.
        let candidates = [0, 1, 2].map(|k| {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let edge = [a.min(b), a.max(b)];
            let span = length(sub(points[&a], points[&b]));
            let crease = match edges[&edge].as_slice() {
                &[i, j] => !flat(points, tris[i], tris[j]),
                _ => true,
            };
            (edge, if crease { span * 1.1 } else { span })
        });
        if let Some((edge, weight)) = candidates.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
            choices.insert(edge, weight);
        }
    }
    let mut order: Vec<_> = choices.into_iter().collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut changed = BTreeSet::new();
    for (edge, _) in order {
        let pair = &edges[&edge];
        if pair.iter().any(|id| changed.contains(id)) {
            continue;
        }
        if tris.len() + pair.len() > budget {
            return Err(format!("minimum angle {limit} needs more than {budget} triangles"));
        }
        let mid = points.last_key_value().map_or(1, |(&id, _)| id + 1);
        points.insert(mid, lerp(points[&edge[0]], points[&edge[1]], 0.5));
        for &id in pair {
            let [start, end, tip] = along(tris[id], edge);
            tris[id] = [start, mid, tip];
            tris.push([mid, end, tip]);
            changed.insert(id);
        }
    }
    Ok(!changed.is_empty())
}

fn refine(points: &mut Points, tris: &mut Vec<Tri>, limit: f64, budget: usize) -> Result<(), String> {
    for _ in 0..20 {
        for _ in 0..16 {
            if !flip(points, tris, limit) {
                break;
            }
        }
        if !split(points, tris, limit, budget)? {
            return Ok(());
        }
    }
    Err(format!("minimum angle {limit} not reached after 20 rounds"))
}

pub(crate) fn refined(mut mesh: Mesh, limit: f64, budget: usize) -> Result<Mesh, String> {
    let mut tris = Vec::new();
    for face in mesh.model.faces.values() {
        if tris.len() + face.len() - 2 > budget {
            return Err(format!("primitive needs more than {budget} triangles before refinement"));
        }
        for pair in face[1..].windows(2) {
            tris.push([face[0], pair[0], pair[1]]);
        }
    }
    let points = &mut mesh.model.vertices;
    if tris.iter().any(|&t| length(normal(points, t)) < 2e-12) {
        return Err("cannot refine a degenerate primitive triangle".into());
    }
    if tris.iter().all(|&t| angle(points, t) >= limit) {
        return Ok(mesh);
    }
    refine(points, &mut tris, limit, budget)?;
    if tris.iter().any(|&t| length(normal(points, t)) < 2e-12) {
        return Err("refinement would leave degenerate triangles".into());
    }
    // A split appends one triangle and replaces the other in place. Reuse
    // each original polygon whose entire fan survived at the same indices.
    let mut rest = tris.as_slice();
    for face in std::mem::take(&mut mesh.model.faces).into_values() {
        let (fan, tail) = rest.split_at(face.len() - 2);
        rest = tail;
        if fan
            .iter()
            .zip(face[1..].windows(2))
            .all(|(t, pair)| *t == [face[0], pair[0], pair[1]])
        {
            mesh.push_face(face);
        } else {
            for tri in fan {
                mesh.push_face(tri.to_vec());
            }
        }
    }
    for tri in rest {
        mesh.push_face(tri.to_vec());
    }
    mesh.keep_ids_ahead();
    Ok(mesh)
}

/// Space straight cylindrical spans before triangulation. For a rectangular
/// strip the limiting angle is atan(chord / height). Keep full quad rings.
pub(crate) fn space_rings(profile: &[[f64; 2]], segments: u32, closed: bool, limit: f64, budget: usize) -> Result<Vec<[f64; 2]>, String> {
    if segments < 3 || profile.len() < 2 {
        return Err("ring spacing needs at least 3 segments and 2 profile points".into());
    }
    let width = 2.0 * (std::f64::consts::PI / f64::from(segments)).sin();
    let step = usize::try_from(segments).unwrap_or(usize::MAX);
    let mut remaining = budget;
    let mut rows = Vec::new();
    let error = || format!("lathe needs more than {budget} triangles");
    for (i, &[radius, y]) in profile.iter().enumerate() {
        rows.push([radius, y]);
        if !closed && i + 1 == profile.len() {
            break;
        }
        let [next, end] = profile[(i + 1) % profile.len()];
        let cost = if radius == 0.0 || next == 0.0 {
            step
        } else {
            step.saturating_mul(2)
        };
        remaining = remaining.checked_sub(cost).ok_or_else(error)?;
        if radius.to_bits() != next.to_bits() || radius <= 0.0 {
            continue;
        }
        let max_span = radius * width / limit.to_radians().tan();
        let mut bands = 1u32;
        while (end - y).abs() > max_span * f64::from(bands) {
            remaining = remaining.checked_sub(cost).ok_or_else(error)?;
            bands += 1;
        }
        for k in 1..bands {
            rows.push([radius, y + (end - y) * f64::from(k) / f64::from(bands)]);
        }
    }
    Ok(rows)
}
