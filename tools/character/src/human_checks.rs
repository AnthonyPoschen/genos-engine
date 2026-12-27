//! Character measurements in model units. Pose checks use zero-based vertex rows
//! in a common frame (+Y up, +Z forward). Bind checks use native document IDs.
mod bind;
use crate::{geometry::bounds, Result, Vec3};
pub use bind::*;
use num_traits::ToPrimitive;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
fn vertex(p: &[Vec3], i: usize) -> Result<Vec3> {
    Ok(*p
        .get(i)
        .filter(|v| v.is_finite())
        .ok_or("Missing or non-finite vertex")?)
}
fn edges(f: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    f.iter().copied().zip(f.iter().cycle().skip(1).copied())
}
fn pierces(from: [Vec3; 3], target: [Vec3; 3]) -> bool {
    let normal = (target[1] - target[0]).cross(target[2] - target[0]);
    let heights = from.map(|p| (p - target[0]).dot(normal));
    (0..3).any(|i| {
        let j = (i + 1) % 3;
        if heights[i] * heights[j] >= 0. {
            return false;
        }
        let hit = from[i].lerp(from[j], heights[i] / (heights[i] - heights[j]));
        (0..3).all(|k| (hit - target[k]).dot(normal.cross(target[(k + 1) % 3] - target[k])) > 0.)
    })
}
/// Return strict crossing pairs of original patch rows using the 0–2 split.
/// Touching, neighbours, containment and coplanar overlaps do not count.
/// # Errors
/// Rejects empty patches and invalid vertices.
pub fn crossing_quads(
    points: &[Vec3],
    first: &[[usize; 4]],
    second: &[[usize; 4]],
) -> Result<Vec<[usize; 2]>> {
    if first.is_empty() || second.is_empty() {
        return Err("Both contact patches must contain faces".into());
    }
    for &i in first.iter().chain(second).flatten() {
        vertex(points, i)?;
    }
    let patch = |rows: &[[usize; 4]]| {
        rows.iter()
            .map(|q| {
                let v = q.map(|i| points[i]);
                let [left_triangles, right_triangles, c, d] = v;
                (
                    bounds(&v),
                    [[left_triangles, right_triangles, c], [left_triangles, c, d]],
                )
            })
            .collect::<Vec<_>>()
    };
    let mut pairs = vec![];
    let right = patch(second);
    for (i, ((lo, hi), left_triangles)) in patch(first).into_iter().enumerate() {
        for (j, &((min, max), right_triangles)) in right.iter().enumerate() {
            if lo.cmple(max).all()
                && hi.cmpge(min).all()
                && !first[i].iter().any(|v| second[j].contains(v))
                && left_triangles.iter().any(|&tri| {
                    right_triangles
                        .iter()
                        .any(|&other| pierces(tri, other) || pierces(other, tri))
                })
            {
                pairs.push([i, j]);
            }
        }
    }
    Ok(pairs)
}
/// Signed upper minus lower distances along equally sampled margins.
/// # Errors
/// Requires a valid rim beginning at a shared corner.
pub fn margin_gap(p: &[Vec3], rim: &[usize]) -> Result<Vec<f64>> {
    if rim.len() < 4 || !rim.len().is_multiple_of(2) {
        return Err("Expected two shared corners and two equally sampled margins".into());
    }
    (1..rim.len() / 2)
        .map(|i| Ok(vertex(p, rim[i])?.y - vertex(p, rim[rim.len() - i])?.y))
        .collect()
}
/// Signed seal and open gaps, then the drop in lip width.
/// # Errors
/// Rejects invalid lip samples.
pub fn mouth_motion(
    rest: &[Vec3],
    sealed: &[Vec3],
    opened: &[Vec3],
    rounded: &[Vec3],
    lips: &[usize],
) -> Result<[f64; 3]> {
    let width = |p: &[Vec3]| -> Result<f64> {
        let (lo, hi) = bounds(
            &lips
                .iter()
                .map(|&i| vertex(p, i))
                .collect::<Result<Vec<_>>>()?,
        );
        Ok(hi.x - lo.x)
    };
    let seal = margin_gap(sealed, lips)?;
    let mid = lips.len() / 4 - 1;
    Ok([
        seal[mid],
        margin_gap(opened, lips)?[mid],
        width(rest)? - width(rounded)?,
    ])
}
/// Mean downward travel and largest displacement for each arch or tongue.
/// # Errors
/// Rejects missing points and empty selections.
pub fn jaw_travel(
    rest: &[Vec3],
    opened: &[Vec3],
    parts: &BTreeMap<String, Vec<usize>>,
) -> Result<BTreeMap<String, [f64; 2]>> {
    parts
        .iter()
        .map(|(name, ids)| {
            let mut down = 0.;
            let mut max = 0_f64;
            if ids.is_empty() {
                return Err("Empty region".into());
            }
            for &i in ids {
                let delta = vertex(opened, i)? - vertex(rest, i)?;
                down -= delta.y;
                max = max.max(delta.length());
            }
            Ok((
                name.clone(),
                [down / ids.len().to_f64().ok_or("Invalid count")?, max],
            ))
        })
        .collect()
}
/// Count rays with visible globe at cell centres in the projected globe window.
/// # Errors
/// Rejects invalid projections, missing vertices and unsampled globes.
pub fn eye_exposure(
    points: &[Vec3],
    faces: &[Vec<usize>],
    globe: &[usize],
    skin: &[usize],
    pitch: f64,
    slope: f64,
) -> Result<usize> {
    if !pitch.is_finite()
        || pitch <= 0.
        || !slope.is_finite()
        || globe.is_empty()
        || skin.is_empty()
    {
        return Err("Supply a positive sample spacing, a globe and skin".into());
    }
    let project = |alpha| -> Result<Vec3> {
        let edge_b = vertex(points, alpha)?;
        Ok(Vec3::new(
            (edge_b.x + slope * edge_b.z) / pitch,
            edge_b.y / pitch,
            edge_b.z,
        ))
    };
    let (origin, limit) = bounds(
        &globe
            .iter()
            .map(|&alpha| project(alpha))
            .collect::<Result<Vec<_>>>()?,
    );
    let size = (limit - origin).ceil();
    let globe: BTreeSet<_> = globe.iter().copied().collect();
    let skin: BTreeSet<_> = skin.iter().copied().collect();
    let mut depth = BTreeMap::new();
    for face in faces {
        for pair in face.get(1..).ok_or("Missing face")?.windows(2) {
            let ids = [face[0], pair[0], pair[1]];
            let active = [&globe, &skin].map(|set| ids.iter().all(|alpha| set.contains(alpha)));
            if !active[0] && !active[1] {
                continue;
            }
            let [origin_xy, second, third] = [
                project(ids[0])? - origin,
                project(ids[1])? - origin,
                project(ids[2])? - origin,
            ];
            let edge_b = second - origin_xy;
            let edge_c = third - origin_xy;
            let det = edge_b.cross(edge_c).z;
            if det.abs() <= 1e-12 {
                continue;
            }
            let (lo, hi) = bounds(&[origin_xy, second, third]);
            let lo = lo.floor().max(Vec3::ZERO);
            let hi = hi.ceil().min(size).max(Vec3::ZERO);
            let grid = |edge_b: f64| edge_b.to_u32().ok_or("Invalid projection");
            for y in grid(lo.y)?..grid(hi.y)? {
                for x in grid(lo.x)?..grid(hi.x)? {
                    let dx = f64::from(x) + 0.5 - origin_xy.x;
                    let dy = f64::from(y) + 0.5 - origin_xy.y;
                    let alpha = (dx * edge_c.y - dy * edge_c.x) / det;
                    let beta = (dy * edge_b.x - dx * edge_b.y) / det;
                    if alpha.min(beta).min(1. - alpha - beta) < -1e-7 {
                        continue;
                    }
                    let hit = depth.entry((x, y)).or_insert([f64::NEG_INFINITY; 2]);
                    for layer in 0..2 {
                        if active[layer] {
                            hit[layer] =
                                hit[layer].max(origin_xy.z + alpha * edge_b.z + beta * edge_c.z);
                        }
                    }
                }
            }
        }
    }
    if !depth.values().any(|edge_b| edge_b[0].is_finite()) {
        return Err("No samples hit the globe".into());
    }
    Ok(depth
        .values()
        .filter(|edge_b| edge_b[0] > edge_b[1])
        .count())
}
/// # Errors
/// Rejects unpaired indices or collapsed edges.
pub fn edge_ratios(rest: &[Vec3], posed: &[Vec3], a: &[usize], b: &[usize]) -> Result<Vec<f64>> {
    if a.len() != b.len() || a.is_empty() {
        return Err("Expected matching edge rows".into());
    }
    a.iter()
        .zip(b)
        .map(|(&i, &j)| {
            let distance = |p: &[Vec3]| -> Result<f64> {
                let d = vertex(p, i)?.distance(vertex(p, j)?);
                if d == 0. || !d.is_finite() {
                    return Err("Collapsed or invalid edge".into());
                }
                Ok(d)
            };
            Ok(distance(posed)? / distance(rest)?)
        })
        .collect()
}
/// # Errors
/// Rejects invalid faces, nonmanifold patches and missing shared edges.
pub fn max_fold_deg(points: &[Vec3], faces: &[Vec<usize>]) -> Result<f64> {
    let mut seen = BTreeMap::<_, Option<Vec3>>::new();
    let mut max = None::<f64>;
    for f in faces {
        let start = vertex(points, *f.first().ok_or("Empty face")?)?;
        let mut n = Vec3::ZERO;
        for (i, j) in edges(f) {
            n += (vertex(points, i)? - start).cross(vertex(points, j)? - start);
        }
        let n = n.try_normalize().ok_or("Invalid face in patch")?;
        for (i, j) in edges(f) {
            let edge = (i.min(j), i.max(j));
            if let Some(other) = seen.get_mut(&edge) {
                let turn = n
                    .angle_between(other.take().ok_or("Nonmanifold patch")?)
                    .to_degrees();
                max = Some(max.unwrap_or_default().max(turn));
            } else {
                seen.insert(edge, Some(n));
            }
        }
    }
    Ok(max.ok_or("Expected a manifold patch with shared edges")?)
}
/// # Errors
/// Rejects empty or invalid regions.
pub fn ground_clearances(
    points: &[Vec3],
    regions: &[Vec<usize>],
    ground_y: f64,
) -> Result<Vec<f64>> {
    regions
        .iter()
        .map(|row| {
            if row.is_empty() {
                return Err("Empty region".into());
            }
            row.iter().try_fold(f64::INFINITY, |h, &i| {
                Ok(h.min(vertex(points, i)?.y - ground_y))
            })
        })
        .collect()
}
/// Signed outline intervals at heights along the projected limb axis.
/// # Errors
/// Rejects axial views or slices that miss the limb.
pub fn limb_profile(
    points: &[Vec3],
    faces: &[Vec<usize>],
    pivot: Vec3,
    proximal: Vec3,
    view: Vec3,
    heights: &[f64],
) -> Result<Vec<[f64; 2]>> {
    let across = (proximal - pivot).cross(view);
    let up = view.cross(across);
    if [across, up]
        .iter()
        .any(|v| !v.is_finite() || v.length() < 1e-9)
    {
        return Err("Choose a view with a visible limb axis".into());
    }
    let axis = up.normalize();
    let width = across.normalize();
    heights
        .iter()
        .map(|&height| {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for (i, j) in faces.iter().flat_map(|f| edges(f)) {
                let start = vertex(points, i)? - pivot;
                let finish = vertex(points, j)? - pivot;
                let y = start.dot(axis);
                let end = finish.dot(axis);
                if (y <= height) != (end <= height) {
                    let x = start.lerp(finish, (height - y) / (end - y)).dot(width);
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo > hi {
                return Err(format!("No limb outline at height {height}").into());
            }
            Ok([lo, hi])
        })
        .collect()
}
