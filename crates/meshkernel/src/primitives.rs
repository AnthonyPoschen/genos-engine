//! Primitives: closed, outward-wound meshes of one object, centred on the origin.

use std::f64::consts::PI;

use crate::Mesh;

/// Above zero; not a number is not.
fn positive(x: f64) -> bool {
    x > 0.0
}

fn fraction(n: u32) -> f64 {
    f64::from(n)
}

fn build(points: &[[f64; 3]], faces: &[&[usize]]) -> Mesh {
    let mut mesh = Mesh::new();
    let ids: Vec<u64> = points.iter().map(|p| mesh.add_vertex(*p)).collect();
    for face in faces {
        let corners: Vec<u64> = face.iter().filter_map(|i| ids.get(*i).copied()).collect();
        mesh.push_face(corners);
    }
    mesh
}

/// A box `size` across (x, y, z): 8 vertices, 6 quads.
///
/// # Errors
/// A side is not above zero.
pub fn cuboid(size: [f64; 3]) -> Result<Mesh, String> {
    if !size.iter().all(|s| positive(*s)) {
        return Err("a box needs every side above zero".into());
    }
    let [x, y, z] = size.map(|s| s * 0.5);
    let points = [
        [-x, -y, -z],
        [x, -y, -z],
        [x, y, -z],
        [-x, y, -z],
        [-x, -y, z],
        [x, -y, z],
        [x, y, z],
        [-x, y, z],
    ];
    let faces: [&[usize]; 6] = [
        &[0, 3, 2, 1],
        &[4, 5, 6, 7],
        &[0, 4, 7, 3],
        &[1, 2, 6, 5],
        &[0, 1, 5, 4],
        &[3, 7, 6, 2],
    ];
    Ok(build(&points, &faces))
}

/// A flat grid in the XZ plane facing +y, `width` along x and `depth` along z,
/// in `cells_x` by `cells_z` quads. Open: one boundary loop.
///
/// # Errors
/// A size is not above zero or a count is zero.
pub fn grid(width: f64, depth: f64, cells_x: u32, cells_z: u32) -> Result<Mesh, String> {
    if !(positive(width) && positive(depth)) || cells_x == 0 || cells_z == 0 {
        return Err("a grid needs a size above zero and at least one cell each way".into());
    }
    let mut mesh = Mesh::new();
    let mut ids = Vec::new();
    for i in 0..=cells_x {
        for j in 0..=cells_z {
            let x = (fraction(i) / fraction(cells_x) - 0.5) * width;
            let z = (fraction(j) / fraction(cells_z) - 0.5) * depth;
            ids.push(mesh.add_vertex([x, 0.0, z]));
        }
    }
    let at = |i: u32, j: u32| {
        ids.get(usize::try_from(i * (cells_z + 1) + j).unwrap_or(usize::MAX))
            .copied()
    };
    for i in 0..cells_x {
        for j in 0..cells_z {
            let corners: Vec<u64> = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)]
                .into_iter()
                .flatten()
                .collect();
            mesh.push_face(corners);
        }
    }
    Ok(mesh)
}

/// A cylinder along y with flat caps: `2 * segments` vertices, `segments`
/// quads and two caps.
///
/// # Errors
/// The radius or height is not above zero, or there are fewer than 3 segments.
pub fn cylinder(radius: f64, height: f64, segments: u32) -> Result<Mesh, String> {
    if !(positive(radius) && positive(height)) || segments < 3 {
        return Err(
            "a cylinder needs a radius and height above zero and 3 or more segments".into(),
        );
    }
    let mut mesh = Mesh::new();
    let (mut bottom, mut top) = (Vec::new(), Vec::new());
    for i in 0..segments {
        let (s, c) = (2.0 * PI * fraction(i) / fraction(segments)).sin_cos();
        bottom.push(mesh.add_vertex([radius * c, -height * 0.5, radius * s]));
        top.push(mesh.add_vertex([radius * c, height * 0.5, radius * s]));
    }
    let n = bottom.len();
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.push_face(vec![bottom[i], top[i], top[j], bottom[j]]);
    }
    mesh.push_face(top.iter().rev().copied().collect());
    mesh.push_face(bottom);
    Ok(mesh)
}

/// A sphere with a pole at +y and -y: `segments` around, `rings` from pole to
/// pole. `2 + segments * (rings - 1)` vertices, triangles at the poles and quads between.
///
/// # Errors
/// The radius is not above zero, or there are fewer than 3 segments or 2 rings.
pub fn uv_sphere(radius: f64, segments: u32, rings: u32) -> Result<Mesh, String> {
    if !positive(radius) || segments < 3 || rings < 2 {
        return Err(
            "a sphere needs a radius above zero, 3 or more segments and 2 or more rings".into(),
        );
    }
    let mut mesh = Mesh::new();
    let north = mesh.add_vertex([0.0, radius, 0.0]);
    let mut rows: Vec<Vec<u64>> = Vec::new();
    for r in 1..rings {
        let (sin_p, cos_p) = (PI * fraction(r) / fraction(rings)).sin_cos();
        let row = (0..segments)
            .map(|i| {
                let (s, c) = (2.0 * PI * fraction(i) / fraction(segments)).sin_cos();
                mesh.add_vertex([radius * sin_p * c, radius * cos_p, radius * sin_p * s])
            })
            .collect();
        rows.push(row);
    }
    let south = mesh.add_vertex([0.0, -radius, 0.0]);
    let n = usize::try_from(segments).unwrap_or(0);
    if let (Some(first), Some(last)) = (rows.first().cloned(), rows.last().cloned()) {
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.push_face(vec![north, first[j], first[i]]);
            mesh.push_face(vec![south, last[i], last[j]]);
        }
    }
    for pair in rows.windows(2) {
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.push_face(vec![pair[1][i], pair[0][i], pair[0][j], pair[1][j]]);
        }
    }
    Ok(mesh)
}
