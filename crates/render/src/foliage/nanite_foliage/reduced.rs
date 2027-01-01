//! Cache reduced triangle meshes per species. No placement or camera-facing
//! geometry is baked into a shrub level.
use super::super::blade;
use super::{build_foliage_clusters, with_coordinates, CachedFoliageMesh};
use genos_math::Vec3;
use std::collections::HashMap;

type Face = [usize; 3];

fn area(face: Face, points: &[[f32; 3]]) -> Vec3 {
    let [a, b, c] = face.map(|i| {
        let [x, y, z] = points[i];
        Vec3::new(x, y, z)
    });
    (b - a).cross(c - a)
}

// Evaluate an edge collapse using the change in oriented area across the
// whole fan. Flat sections can lose subdivisions cheaply, while a collapse
// across a folded leaf or along its outer contour costs more.
fn cost(
    from: usize,
    to: usize,
    points: &[[f32; 3]],
    faces: &[Face],
    fans: &[Vec<usize>],
) -> Option<(f32, usize)> {
    let mut removed = 0;
    let mut change = Vec3::ZERO;
    let mut bend = 0.;
    for &i in &fans[from] {
        let face = faces[i];
        let before = area(face, points);
        let after = if face.contains(&to) {
            removed += 1;
            Vec3::ZERO
        } else {
            let next = area(face.map(|v| if v == from { to } else { v }), points);
            if before.dot(next) <= 0. {
                return None;
            }
            next
        };
        change += before - after;
        bend += before.length() * after.length() - before.dot(after);
    }
    // Never discard the final face of a disconnected leaf or twig.
    if removed == 0 || (removed == fans[from].len() && removed == fans[to].len()) {
        return None;
    }
    let [x, y, z] = std::array::from_fn(|i| points[from][i] - points[to][i]);
    let length2 = x * x + y * y + z * z;
    Some((
        change.length_squared() + bend.max(0.) + 0.000_001 * length2 * length2,
        removed,
    ))
}

// Sum projected triangle areas, counting both sides of each leaf. This is
// a guard against stripping foliage, not a measurement of occlusion.
fn projected(n: Vec3) -> Vec3 {
    Vec3::new(n.x.abs(), n.y.abs(), n.z.abs())
}

fn simplify(points: &[[f32; 3]], target: usize) -> Vec<Face> {
    let mut welded = HashMap::new();
    let mut faces: Vec<_> = (0..points.len() / 3)
        .map(|i| {
            std::array::from_fn(|j| {
                let index = 3 * i + j;
                *welded
                    .entry(points[index].map(f32::to_bits))
                    .or_insert(index)
            })
        })
        .collect();
    let mut cover = faces
        .iter()
        .fold(Vec3::ZERO, |sum, &f| sum + projected(area(f, points)));
    let minimum = cover * 0.8;
    let mut fans = vec![Vec::new(); points.len()];
    let mut edges = Vec::new();
    let mut busy = vec![false; points.len()];
    let mut remap: Vec<_> = (0..points.len()).collect();
    while faces.len() > target {
        for list in &mut fans {
            list.clear();
        }
        for (i, face) in faces.iter().enumerate() {
            for &v in face {
                fans[v].push(i);
            }
        }
        edges.clear();
        for (from, list) in fans.iter().enumerate() {
            if list.is_empty() || list.len() > 64 {
                continue;
            }
            let mut best = None;
            for &i in list {
                for &to in &faces[i] {
                    if to == from {
                        continue;
                    }
                    if let Some((error, n)) = cost(from, to, points, &faces, &fans) {
                        if best.is_none_or(|(prev, _, _, _)| error < prev) {
                            best = Some((error, from, to, n));
                        }
                    }
                }
            }
            edges.extend(best);
        }
        edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // Re-evaluate the neighbours of cheap edges before spending the
        // remaining budget on much more expensive silhouette changes.
        let limit = edges.get(edges.len() / 4).map_or(0., |e| e.0 * 2.);
        busy.fill(false);
        let mut left = faces.len() - target;
        // Each affected triangle participates in at most one collapse per pass.
        for &(error, from, to, n) in &edges {
            if error > limit && left < faces.len() - target {
                break;
            }
            if busy[from] || busy[to] || n > left {
                continue;
            }
            for &i in fans[from].iter().chain(&fans[to]) {
                for &v in &faces[i] {
                    busy[v] = true;
                }
            }
            for &i in &fans[from] {
                let face = faces[i];
                let next = face.map(|v| if v == from { to } else { v });
                cover += projected(area(next, points)) - projected(area(face, points));
            }
            if cover.x < minimum.x || cover.y < minimum.y || cover.z < minimum.z {
                faces.retain_mut(|face| remapped(face, &remap));
                return faces;
            }
            remap[from] = to;
            left -= n;
            if left == 0 {
                break;
            }
        }
        if left == faces.len() - target {
            break;
        }
        faces.retain_mut(|face| remapped(face, &remap));
    }
    faces
}

fn remapped(face: &mut Face, remap: &[usize]) -> bool {
    *face = face.map(|v| remap[v]);
    let [a, b, c] = *face;
    a != b && a != c && b != c
}

pub(crate) fn shrub(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    level: usize,
) -> CachedFoliageMesh {
    let target = (points.len() / 3 * [7, 3, 1][level]).div_ceil(10);
    let faces = simplify(points, target);
    let gather = |values: &[[f32; 3]]| {
        faces
            .iter()
            .flatten()
            .filter_map(|&i| values.get(i).copied())
            .collect::<Vec<_>>()
    };
    build_foliage_clusters(&gather(points), &gather(normals), &gather(colors), 0)
}

pub(crate) fn infill(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    far: bool,
) -> CachedFoliageMesh {
    // The mown tuft has seven triangles per crown. Merge their base widths
    // into one or three representative blades without moving the crown.
    let uv = blade::coordinates(points, colors);
    let mut coords = Vec::new();
    let mut positions = Vec::new();
    let mut directions = Vec::new();
    let mut tints = Vec::new();
    let leaves: &[usize] = if far { &[2] } else { &[0, 3, 5] };
    for (index, crown) in points.as_chunks::<21>().0.iter().enumerate() {
        for &leaf in leaves {
            let offset = leaf * 3;
            let [a, b, tip] = [crown[offset], crown[offset + 1], crown[offset + 2]];
            let widen = |p: [f32; 3]| {
                std::array::from_fn(|k| {
                    let center = f32::midpoint(a[k], b[k]);
                    center + (p[k] - center) * if far { 7. } else { 7. / 3. }
                })
            };
            positions.extend([widen(a), widen(b), tip]);
            let start = index * 21 + offset;
            coords.extend_from_slice(&uv[start..start + 3]);
            directions.extend_from_slice(&normals[start..start + 3]);
            tints.extend_from_slice(&colors[start..start + 3]);
        }
    }
    with_coordinates(points, &positions, &directions, &tints, &coords, 0)
}

#[test]
fn retain_separate_leaves_and_projected_area() {
    let mut points = Vec::new();
    for z in [0., 1., 2.] {
        for i in 0..50u16 {
            let x = f32::from(i);
            let y = x + 1.;
            points.extend([
                [x, 0., z],
                [x, 1., z],
                [y, 0., z],
                [y, 0., z],
                [x, 1., z],
                [y, 1., z],
            ]);
        }
    }
    for target in [210, 90, 30] {
        let faces = simplify(&points, target);
        assert_eq!(faces.len(), target);
        for layer in [0_f32, 1., 2.] {
            let cover: f32 = faces
                .iter()
                .filter(|f| points[f[0]][2].to_bits() == layer.to_bits())
                .map(|&f| area(f, &points).z.abs() * 0.5)
                .sum();
            assert!((cover - 50.).abs() < 0.01);
        }
    }
}
