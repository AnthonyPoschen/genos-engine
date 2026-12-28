//! Lower triangle counts for painted vegetation. Each root stays in the draw.
use super::{build_foliage_clusters, CachedFoliageMesh};
use genos_math::Vec3;

pub(crate) fn shrub(
    points: &[[f32; 3]],
    tint: [f32; 3],
    source_colors: &[[f32; 3]],
) -> CachedFoliageMesh {
    // Fit separate horizontal sections to the source so spreading and upright
    // species keep their different widths. Close both ends for elevated views.
    let mut rings = [[[0.; 3]; 8]; 3];
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    for &p in points {
        low = low.min(p[1]);
        high = high.max(p[1]);
    }
    let span = high - low;
    for (ring, t) in rings.iter_mut().zip([0.18, 0.52, 0.84]) {
        let y = low + t * span;
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for &[x, h, z] in points {
            if (h - y).abs() <= span * 0.25 {
                lo = [lo[0].min(x), lo[1].min(z)];
                hi = [hi[0].max(x), hi[1].max(z)];
            }
        }
        if !lo[0].is_finite() {
            for &[x, _, z] in points {
                lo = [lo[0].min(x), lo[1].min(z)];
                hi = [hi[0].max(x), hi[1].max(z)];
            }
        }
        for (p, [u, v]) in ring.iter_mut().zip([
            [0., 0.5],
            [0.11, 0.11],
            [0.5, 0.],
            [0.89, 0.11],
            [1., 0.5],
            [0.89, 0.89],
            [0.5, 1.],
            [0.11, 0.89],
        ]) {
            *p = [lo[0] + (hi[0] - lo[0]) * u, y, lo[1] + (hi[1] - lo[1]) * v];
        }
    }
    let cap = |r: usize, y| {
        [
            f32::midpoint(rings[r][0][0], rings[r][4][0]),
            y,
            rings[r][0][2],
        ]
    };
    let mut vertices = Vec::with_capacity(144);
    let mut normals = Vec::with_capacity(144);
    let mut colors = Vec::with_capacity(144);
    let [cx, cy, cz] = cap(1, f32::midpoint(low, high));
    let mut face = |tri: [[f32; 3]; 3]| {
        let [a, b, c] = tri.map(|[x, y, z]| Vec3::new(x, y, z));
        let n = (b - a).cross(c - a);
        if n.length_squared() > 1e-14 {
            for p in tri {
                // Matching normals let the cluster builder weld the shared edges.
                let radial = Vec3::new(p[0] - cx, p[1] - cy, p[2] - cz);
                let n = if radial.length_squared() > 1e-14 {
                    radial
                } else {
                    n
                }
                .normalize();
                vertices.push(p);
                normals.push([n.x, n.y, n.z]);
                colors.push(tint.map(|v| v * (0.65 + 0.55 * (p[1] - low) / span)));
            }
        }
    };
    for i in 0..8 {
        let j = (i + 1) % 8;
        face([cap(0, low), rings[0][i], rings[0][j]]);
        for [a, b] in rings.array_windows() {
            face([a[i], b[i], a[j]]);
            face([a[j], b[i], b[j]]);
        }
        face([cap(2, high), rings[2][j], rings[2][i]]);
    }
    if !source_colors.is_empty() {
        for (tri, n, tint) in fringe(points, source_colors, Vec3::new(cx, cy, cz), span) {
            vertices.extend(tri);
            normals.extend([[n.x, n.y, n.z]; 3]);
            colors.extend([tint; 3]);
        }
    }
    build_foliage_clusters(&vertices, &normals, &colors, 0)
}

pub(crate) fn infill(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    far: bool,
) -> CachedFoliageMesh {
    // The mown tuft has seven triangles per crown. Merge their base widths
    // into one or three representative blades without moving the crown.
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
            directions.extend_from_slice(&normals[start..start + 3]);
            tints.extend_from_slice(&colors[start..start + 3]);
        }
    }
    build_foliage_clusters(&positions, &directions, &tints, 0)
}

#[test]
fn reduced_shrub_keeps_broad_cover_from_both_sides_and_above() {
    let points = [0., 0.5, 1.].map(|h| [[-1., h, -0.5], [1., h, 0.5]]);
    let mesh = shrub(points.as_flattened(), [0.1, 0.3, 0.1], &[]);
    let mut area = Vec3::ZERO;
    for cluster in &mesh.clusters {
        let first = usize::try_from(cluster.index_offset).unwrap();
        let end = first + 3 * usize::try_from(cluster.triangle_count()).unwrap();
        for face in mesh.indices[first..end].as_chunks::<3>().0 {
            let [a, b, c] = face.map(|i| {
                let [x, y, z, _] =
                    mesh.vertices[usize::try_from(cluster.vertex_offset + i).unwrap()].pos_u;
                Vec3::new(x, y, z)
            });
            let n = (b - a).cross(c - a);
            // A closed convex surface crosses each projected ray twice.
            area = area + Vec3::new(n.x.abs(), n.y.abs(), n.z.abs()) * 0.25;
        }
    }
    assert!(area.x > 0.75 && area.y > 1.5 && area.z > 1.5, "{area:?}");
}
// Keep the outermost leafy facet from each run of the source mesh. Enlarge
// it in its own plane to represent neighbouring leaves at a few pixels each.
fn fringe<'a>(
    points: &'a [[f32; 3]],
    colors: &'a [[f32; 3]],
    center: Vec3,
    height: f32,
) -> impl Iterator<Item = ([[f32; 3]; 3], Vec3, [f32; 3])> + 'a {
    let triangles = points.as_chunks::<3>().0;
    let run = triangles.len().div_ceil(128).max(1);
    triangles
        .chunks(run)
        .enumerate()
        .filter_map(move |(i, group)| {
            let (p, n, tint) = group
                .iter()
                .enumerate()
                .filter_map(|(j, tri)| {
                    let tint = *colors.get(3 * (i * run + j))?;
                    if tint[1] <= tint[0].max(tint[2]) {
                        return None;
                    }
                    let [a, b, c] = tri.map(|[x, y, z]| Vec3::new(x, y, z));
                    let normal = (b - a).cross(c - a);
                    (normal.length_squared() > 1e-16)
                        .then(|| ((a + b + c) / 3., normal.normalize(), tint))
                })
                .max_by(|(a, ..), (b, ..)| {
                    (*a - center)
                        .length_squared()
                        .total_cmp(&(*b - center).length_squared())
                })?;
            let axis = if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
            let s = n.cross(axis).normalize();
            let t = n.cross(s);
            let (a, b) =
                (genos_math::f32_from_f64(f64::from(u32::try_from(i).ok()?)) * 2.4).sin_cos();
            let head = (s * a + t * b) * (0.14 * height);
            let side = (t * a - s * b) * (0.085 * height);
            let tri =
                [p + head, p - head * 0.5 + side, p - head * 0.5 - side].map(|v| [v.x, v.y, v.z]);
            Some((tri, n, tint))
        })
}
