//! Cache reduced triangle meshes per species. No placement or camera-facing
//! geometry is baked into a level.
use super::super::blade;
use super::{with_coordinates, CachedFoliageMesh};
use genos_math::Vec3;
use std::collections::HashMap;

type Face = [usize; 3];

struct Triangle {
    source: usize,
    vertices: Face,
    oriented_area: Vec3,
    size: f32,
}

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
    faces: &[Triangle],
    fans: &[Vec<usize>],
    tree: bool,
) -> Option<(f32, usize)> {
    let mut removed = 0;
    let mut change = Vec3::ZERO;
    let mut bend = 0.;
    let mut footprint = Vec3::ZERO;
    let mut fan_area = 0.;
    for &i in &fans[from] {
        let Triangle {
            vertices: face,
            oriented_area: before,
            size,
            ..
        } = faces[i];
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
        bend += size * after.length() - before.dot(after);
        if tree {
            footprint += projected(before) - projected(after);
            fan_area += size;
        }
    }
    // Never discard the final face of a disconnected leaf or twig.
    if removed == 0 || (removed == fans[from].len() && removed == fans[to].len()) {
        return None;
    }
    // Opposite faces of a two-sided leaf cancel in the oriented sum.
    if tree && footprint.length_squared() > (0.3 * fan_area).powi(2) {
        return None;
    }
    let [x, y, z] = std::array::from_fn(|i| points[from][i] - points[to][i]);
    let length2 = x * x + y * y + z * z;
    Some((
        change.length_squared()
            + footprint.length_squared()
            + bend.max(0.)
            + 0.000_001 * length2 * length2,
        removed,
    ))
}

// Sum projected triangle areas, counting both sides of each leaf. This is
// a guard against stripping foliage, not a measurement of occlusion.
fn projected(n: Vec3) -> Vec3 {
    Vec3::new(n.x.abs(), n.y.abs(), n.z.abs())
}

fn weld(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    uv: &[[f32; 2]],
) -> (Vec<Triangle>, Vec<bool>) {
    let mut welded = HashMap::with_capacity(points.len() / 2);
    let mut hard = vec![false; points.len()];
    let mut faces = Vec::with_capacity(points.len() / 3);
    for source in 0..points.len() / 3 {
        let green = colors
            .get(source * 3)
            .is_some_and(|[r, g, b]| g > r && g > b);
        let vertices = std::array::from_fn(|j| {
            let i = source * 3 + j;
            let key = (points[i].map(f32::to_bits), uv[i].map(f32::to_bits), green);
            let v = *welded.entry(key).or_insert(i);
            if let (Some(&a), Some(&b)) = (normals.get(v), normals.get(i)) {
                hard[v] |= a.map(f32::to_bits) != b.map(f32::to_bits);
            }
            v
        });
        let oriented_area = area(vertices, points);
        faces.push(Triangle {
            source,
            vertices,
            oriented_area,
            size: oriented_area.length(),
        });
    }
    (faces, hard)
}

fn simplify(points: &[[f32; 3]], faces: &mut Vec<Triangle>, target: usize, tree: bool) {
    let mut cover = faces
        .iter()
        .fold(Vec3::ZERO, |sum, f| sum + projected(f.oriented_area));
    let minimum = cover * if tree { 0.94 } else { 0.8 };
    let mut fans = vec![Vec::new(); points.len()];
    let mut edges = Vec::new();
    let mut neighbors = Vec::new();
    let mut busy = vec![false; points.len()];
    let mut remap: Vec<_> = (0..points.len()).collect();
    while faces.len() > target {
        for list in &mut fans {
            list.clear();
        }
        for (i, face) in faces.iter().enumerate() {
            for &v in &face.vertices {
                fans[v].push(i);
            }
        }
        edges.clear();
        for (from, list) in fans.iter().enumerate() {
            if list.is_empty() || list.len() > 64 {
                continue;
            }
            let mut best = None;
            neighbors.clear();
            for &i in list {
                for &to in &faces[i].vertices {
                    if to == from || neighbors.contains(&to) {
                        continue;
                    }
                    neighbors.push(to);
                    if let Some((error, n)) = cost(from, to, points, faces, &fans, tree) {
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
        let limit = edges
            .get(edges.len() / if tree { 2 } else { 4 })
            .map_or(0., |e| e.0 * 2.);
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
                for &v in &faces[i].vertices {
                    busy[v] = true;
                }
            }
            for &i in &fans[from] {
                let face = &mut faces[i];
                let next = face.vertices.map(|v| if v == from { to } else { v });
                let updated = area(next, points);
                cover += projected(updated) - projected(face.oriented_area);
                face.oriented_area = updated;
                face.size = updated.length();
            }
            if cover.x < minimum.x || cover.y < minimum.y || cover.z < minimum.z {
                faces.retain_mut(|face| remapped(&mut face.vertices, &remap));
                return;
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
        faces.retain_mut(|face| remapped(&mut face.vertices, &remap));
    }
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
    reduce(points, normals, colors, target, false)
}

pub(crate) fn tree(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    level: usize,
) -> CachedFoliageMesh {
    let target = (points.len() / 3 * [6, 3][level]).div_ceil(10);
    reduce(points, normals, colors, target, true)
}

fn reduce(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    target: usize,
    tree: bool,
) -> CachedFoliageMesh {
    let uv = blade::coordinates(points, colors);
    let (mut faces, hard) = weld(points, normals, colors, &uv);
    simplify(points, &mut faces, target, tree);
    let count = faces.len() * 3;
    let mut positions = Vec::with_capacity(count);
    let mut directions = Vec::with_capacity(count.min(normals.len()));
    let mut tints = Vec::with_capacity(count.min(colors.len()));
    let mut coords = Vec::with_capacity(count);
    for face in faces {
        for (j, v) in face.vertices.into_iter().enumerate() {
            let original = 3 * face.source + j;
            positions.push(points[v]);
            coords.push(uv[v]);
            let normal = if hard[v] { original } else { v };
            if let Some(&n) = normals.get(normal) {
                directions.push(n);
            }
            if let Some(&c) = colors.get(original) {
                tints.push(c);
            }
        }
    }
    with_coordinates(points, &positions, &directions, &tints, &coords, 0)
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
        let (mut faces, _) = weld(&points, &[], &[], &vec![[0.; 2]; points.len()]);
        simplify(&points, &mut faces, target, false);
        assert_eq!(faces.len(), target);
        for layer in [0_f32, 1., 2.] {
            let cover: f32 = faces
                .iter()
                .filter(|f| points[f.vertices[0]][2].to_bits() == layer.to_bits())
                .map(|f| area(f.vertices, &points).z.abs() * 0.5)
                .sum();
            assert!((cover - 50.).abs() < 0.01);
        }
    }
}

#[test]
fn tree_levels_keep_both_sides_of_a_leaf_and_the_bark_at_its_root() {
    let mut points = vec![[0., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut normals = vec![[1., 0., 0.]; 3];
    let mut colors = vec![[0.4, 0.2, 0.]; 3];
    for z in [0., 4.] {
        for i in 0..25_u16 {
            let left = f32::from(i);
            let right = left + 1.;
            let low = [left, 0., z];
            let high = [left, 1., z];
            let next_low = [right, 0., z];
            let next_high = [right, 1., z];
            let front = [low, next_low, high, next_low, next_high, high];
            points.extend(front);
            points.extend(front.into_iter().rev());
            normals.extend([[0., 0., 1.]; 6]);
            normals.extend([[0., 0., -1.]; 6]);
            colors.extend([[0.1, 0.9, 0.]; 6]);
            colors.extend([[0.2, 0.6, 0.]; 6]);
        }
    }
    let full = super::build_foliage_clusters(&points, &normals, &colors, 0);
    let offset = |n| usize::try_from(n).unwrap_or_default();
    for (level, expected) in [(0, 121), (1, 61)] {
        let mesh = tree(&points, &normals, &colors, level);
        assert_eq!(mesh.indices.len() / 3, expected);
        assert!(mesh.vertices.iter().all(|v| full.vertices.contains(v)));
        let mut cover = [0.; 5];
        for rec in &mesh.clusters {
            let base = offset(rec.vertex_offset);
            let start = offset(rec.index_offset);
            let end = start + 3 * offset(rec.triangle_count());
            for tri in mesh.indices[start..end].as_chunks::<3>().0 {
                let vertices = tri.map(|i| mesh.vertices[base + offset(i)]);
                let [a, b, c] = vertices.map(|v| Vec3::new(v.pos_u[0], v.pos_u[1], v.pos_u[2]));
                let [nx, _, nz, _] = vertices[0].normal_v;
                assert!(vertices.iter().all(|v| {
                    v.color_skin[0] & 0x00ff_ffff == vertices[0].color_skin[0] & 0x00ff_ffff
                }));
                let normal = Vec3::new(nx, 0., nz);
                let index = if nx > 0. {
                    4
                } else {
                    assert!(vertices.iter().all(|v| (v.pos_u[2] - a.z).abs() < 0.001));
                    usize::from(a.z > 0.) * 2 + usize::from(nz < 0.)
                };
                cover[index] += (b - a).cross(c - a).dot(normal) * 0.5;
            }
        }
        assert_eq!(
            cover.map(f32::to_bits),
            [25_f32, 25., 25., 25., 0.5].map(f32::to_bits)
        );
    }
}
