//! Primitives: closed, outward-wound meshes of one object, centred on the origin.

use std::f64::consts::PI;

use crate::Mesh;

mod refine;
mod strip;
mod tube;
pub use tube::tube;
pub use strip::{beveled_strip, strip};
pub(crate) use refine::{refined, space_rings};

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
    let faces: [&[usize]; 6] = [&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 4, 7, 3], &[1, 2, 6, 5], &[0, 1, 5, 4], &[3, 7, 6, 2]];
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
    let at = |i: u32, j: u32| ids.get(usize::try_from(i * (cells_z + 1) + j).unwrap_or(usize::MAX)).copied();
    for i in 0..cells_x {
        for j in 0..cells_z {
            let corners: Vec<u64> = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)].into_iter().flatten().collect();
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
        return Err("a cylinder needs a radius and height above zero and 3 or more segments".into());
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
        return Err("a sphere needs a radius above zero, 3 or more segments and 2 or more rings".into());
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

/// A solid of revolution about y: `profile` is `[radius, height]` points in
/// order, turned through `segments` steps. A point with radius 0 is a pole on
/// the axis. An open profile is capped at each end that is off the axis; a
/// `closed` profile joins its last point to its first and needs no cap (a
/// ring, or a tube with its bore). Walk the outside up and the bore down so
/// the faces face out.
///
/// # Errors
/// Fewer than 2 points (3 when closed), a negative or non-finite value, two
/// points in a row on the axis, or fewer than 3 segments.
pub fn lathe(profile: &[[f64; 2]], segments: u32, closed: bool) -> Result<Mesh, String> {
    lathe_caps(profile, segments, closed, false, usize::MAX)
}

fn check_grid(rows: usize, segments: u32, budget: usize) -> Result<(), String> {
    if !segments.is_multiple_of(2) {
        return Err("grid caps need an even segment count".into());
    }
    let n = usize::try_from(segments).unwrap_or(usize::MAX);
    let span = n / 4;
    let caps = span.saturating_mul(n / 2 - span).saturating_mul(2);
    let faces = (rows - 1).saturating_mul(n).saturating_add(caps);
    if faces > budget {
        return Err(format!("grid capped mesh needs {faces} faces, only {budget} remain under max_faces"));
    }
    Ok(())
}

pub(crate) fn lathe_caps(profile: &[[f64; 2]], segments: u32, closed: bool, grid: bool, budget: usize) -> Result<Mesh, String> {
    if segments < 3 {
        return Err("a lathe needs 3 or more segments".into());
    }
    if profile.len() < if closed { 3 } else { 2 } {
        return Err("a lathe profile needs 2 or more points, 3 when closed".into());
    }
    if profile.iter().flatten().any(|v| !v.is_finite()) || profile.iter().any(|p| p[0] < 0.0) {
        return Err("a lathe profile is [radius, height] points with radius 0 or more".into());
    }
    let n = profile.len();
    let links = if closed { n } else { n - 1 };
    if profile.iter().zip(profile.iter().cycle().skip(1)).take(links).any(|(a, b)| (a[0] - b[0]).abs() <= f64::EPSILON && (a[1] - b[1]).abs() <= f64::EPSILON) {
        return Err("repeated lathe point would create a ring of zero-area faces".into());
    }
    if (0..links).any(|k| profile[k][0] == 0.0 && profile[(k + 1) % n][0] == 0.0) {
        return Err("two lathe points in a row lie on the axis; the face between them would have no area".into());
    }
    if grid {
        if closed || profile.iter().any(|p| p[0] == 0.0) {
            return Err("grid caps need an open lathe profile with positive radii".into());
        }
        check_grid(n, segments, budget)?;
    }
    Ok(ring_mesh(profile.iter().map(|&[r, h]| [h, 0.0, 0.0, r, r]), segments, closed, grid))
}

/// Limit the outer rings to a regular polygon. Corners point along +X
/// and its rotations. Smaller rings (such as a bore) remain circular.
pub(crate) fn lathe_flats(
    profile: &[[f64; 2]], segments: u32, closed: bool, flats: u32, radius: f64, budget: usize,
) -> Result<Mesh, String> {
    if flats < 3 || !segments.is_multiple_of(flats) || segments / flats < 3 || !radius.is_finite() || radius <= 0.0 {
        return Err("use flats >= 3, positive flat_radius and at least 3 equal segments per flat".into());
    }
    let links = profile.len().saturating_sub(usize::from(!closed));
    let faces = links.saturating_mul(usize::try_from(segments).unwrap_or(usize::MAX)).saturating_add(if closed { 0 } else { 2 });
    if faces > budget {
        return Err(format!("lathe with flats needs up to {faces} faces, only {budget} remain under max_faces"));
    }
    let mut mesh = lathe_caps(profile, segments, closed, false, budget)?;
    let sector = 2.0 * PI / fraction(flats);
    let limit = radius / if (segments / flats).is_multiple_of(2) { 1.0 } else { (PI / fraction(segments)).cos() };
    for (a, b) in profile.iter().zip(profile.iter().cycle().skip(1)).take(links) {
        if (a[1] - b[1]).abs() <= f64::EPSILON && a[0].min(b[0]) >= limit {
            return Err("flat_radius collapses two rings at the same height".into());
        }
    }
    for [x, _, z] in mesh.model.vertices.values_mut() {
        let angle = z.atan2(*x).rem_euclid(sector) - sector * 0.5;
        let distance = x.hypot(*z) * angle.cos();
        if distance > radius {
            *x *= radius / distance;
            *z *= radius / distance;
        }
    }
    Ok(mesh)
}

/// Join horizontal ellipses `[height, center_x, center_z, radius_x, radius_z]`
/// with quad strips and cap the two ends. The first vertex points along +x.
///
/// # Errors
/// Refuses invalid sections, fewer than three segments or a mesh above the face budget.
pub fn loft(sections: &[[f64; 5]], segments: u32, face_budget: usize) -> Result<Mesh, String> {
    loft_caps(sections, segments, false, face_budget)
}

pub(crate) fn loft_caps(sections: &[[f64; 5]], segments: u32, grid: bool, face_budget: usize) -> Result<Mesh, String> {
    if sections.len() < 2 {
        return Err("a loft needs at least two sections".into());
    }
    if segments < 3 {
        return Err("a loft needs at least 3 segments".into());
    }
    let faces = (sections.len() - 1).saturating_mul(usize::try_from(segments).unwrap_or(usize::MAX)).saturating_add(2);
    if faces > face_budget {
        return Err(format!("loft needs {faces} faces, only {face_budget} remain under max_faces"));
    }
    let mut previous = f64::NEG_INFINITY;
    for (i, &[y, x, z, rx, rz]) in sections.iter().enumerate() {
        if !y.is_finite() || y <= previous {
            return Err(format!("loft sections[{i}] needs a finite height above the previous section"));
        }
        for (axis, center, radius) in [("x", x, rx), ("z", z, rz)] {
            if radius <= 0.0 || !radius.is_finite() {
                return Err(format!("loft sections[{i}] needs a positive finite radius on {axis}"));
            }
            let (low, high) = (center - radius, center + radius);
            if !low.is_finite() || !high.is_finite() || low >= center || high <= center {
                return Err(format!("loft sections[{i}] has unrepresentable bounds on {axis}"));
            }
        }
        previous = y;
    }
    if grid {
        check_grid(sections.len(), segments, face_budget)?;
    }
    Ok(ring_mesh(sections.iter().copied(), segments, false, grid))
}

fn ring_mesh(sections: impl Iterator<Item = [f64; 5]>, segments: u32, closed: bool, grid: bool) -> Mesh {
    let mut mesh = Mesh::new();
    let rings: Vec<Vec<u64>> = sections
        .map(|[y, x, z, rx, rz]| {
            if rx == 0.0 {
                vec![mesh.add_vertex([x, y, z])]
            } else {
                (0..segments)
                    .map(|i| {
                        let (s, c) = (2.0 * PI * fraction(i) / fraction(segments)).sin_cos();
                        mesh.add_vertex([x + rx * c, y, z + rz * s])
                    })
                    .collect()
            }
        })
        .collect();
    join_rings(mesh, &rings, segments, closed, grid)
}

fn join_rings(mut mesh: Mesh, rings: &[Vec<u64>], segments: u32, closed: bool, grid: bool) -> Mesh {
    let n = rings.len();
    let links = if closed { n } else { n - 1 };
    let seg = usize::try_from(segments).unwrap_or(0);
    for k in 0..links {
        let (a, b) = (&rings[k], &rings[(k + 1) % n]);
        for i in 0..seg {
            let j = (i + 1) % seg;
            match (a.len(), b.len()) {
                (1, _) => mesh.push_face(vec![a[0], b[i], b[j]]),
                (_, 1) => mesh.push_face(vec![a[i], b[0], a[j]]),
                _ => mesh.push_face(vec![a[i], b[i], b[j], a[j]]),
            };
        }
    }
    if !closed {
        // Each cap runs its ring against the strip beside it, so the winding stays consistent.
        let (first, last) = (&rings[0], &rings[n - 1]);
        if grid {
            mesh.grid_cap(first);
            mesh.grid_cap(&last.iter().rev().copied().collect::<Vec<_>>());
            return mesh;
        }
        if first.len() > 1 {
            mesh.push_face(first.clone());
        }
        if last.len() > 1 {
            mesh.push_face(last.iter().rev().copied().collect());
        }
    }
    mesh
}

/// A prism: the polygon `outline` (`[x, y]` points, either winding, no
/// crossing edges) in the xy plane, `depth` deep along z and centred on
/// z = 0. A convex outline caps with one face; a concave one is cut into
/// triangles. `bevel` above zero rounds the edges round each cap by that
/// width in `segments` steps (a quarter circle; one step is a chamfer), so
/// a machined or moulded part does not read as a sharp box.
///
/// # Errors
/// Fewer than 3 points, a non-finite value, a depth not above zero, an
/// outline with no area, a negative bevel, a bevel of half the depth or
/// more, or a bevel with no segments.
pub fn prism(outline: &[[f64; 2]], depth: f64, bevel: f64, segments: u32) -> Result<Mesh, String> {
    if outline.len() < 3 || outline.iter().flatten().any(|v| !v.is_finite()) {
        return Err("a prism outline needs 3 or more [x, y] points".into());
    }
    if !positive(depth) {
        return Err("a prism needs a depth above zero".into());
    }
    if !(bevel >= 0.0 && bevel < depth * 0.5) {
        return Err("a prism bevel is 0 or more and less than half the depth".into());
    }
    if bevel > 0.0 && segments == 0 {
        return Err("a bevel needs 1 or more segments".into());
    }
    let n = outline.len();
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        * 0.5;
    if area.abs() < 1e-12 {
        return Err("the prism outline has no area".into());
    }
    let ccw: Vec<[f64; 2]> = if area > 0.0 { outline.to_vec() } else { outline.iter().rev().copied().collect() };
    let mut mesh = Mesh::new();
    let half = depth * 0.5;
    // Rings from the back cap to the front cap: (inset, z).
    let mut rings: Vec<(f64, f64)> = Vec::new();
    let steps = if bevel > 0.0 { segments } else { 0 };
    for k in (0..=steps).rev() {
        let t = if steps == 0 { 0.0 } else { fraction(k) / fraction(steps) * PI * 0.5 };
        rings.push((bevel * (1.0 - t.cos()), -(half - bevel + bevel * t.sin())));
    }
    for k in 0..=steps {
        let t = if steps == 0 { 0.0 } else { fraction(k) / fraction(steps) * PI * 0.5 };
        rings.push((bevel * (1.0 - t.cos()), half - bevel + bevel * t.sin()));
    }
    let ids: Vec<Vec<u64>> = rings
        .iter()
        .map(|&(inset, z)| inset_polygon(&ccw, inset).iter().map(|p| mesh.add_vertex([p[0], p[1], z])).collect())
        .collect();
    for pair in ids.windows(2) {
        let (back, front) = (&pair[0], &pair[1]);
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.push_face(vec![back[i], back[j], front[j], front[i]]);
        }
    }
    let (back, front) = (&ids[0], &ids[ids.len() - 1]);
    for cap in cap_polygons(&inset_polygon(&ccw, bevel)) {
        mesh.push_face(cap.iter().map(|&k| front[k]).collect());
        mesh.push_face(cap.iter().rev().map(|&k| back[k]).collect());
    }
    Ok(mesh)
}

/// A counter-clockwise polygon moved inward by `by` along its edge normals
/// (mitred corners, each corner's move held to three times `by`).
fn inset_polygon(ccw: &[[f64; 2]], by: f64) -> Vec<[f64; 2]> {
    if by == 0.0 {
        return ccw.to_vec();
    }
    let n = ccw.len();
    let inward = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-12);
        [-dy / len, dx / len]
    };
    (0..n)
        .map(|i| {
            let (prev, here, next) = (ccw[(i + n - 1) % n], ccw[i], ccw[(i + 1) % n]);
            let (a, b) = (inward(prev, here), inward(here, next));
            let along = 1.0 + a[0] * b[0] + a[1] * b[1];
            let mut m = if along > 1e-6 { [(a[0] + b[0]) / along, (a[1] + b[1]) / along] } else { a };
            let len = (m[0] * m[0] + m[1] * m[1]).sqrt();
            if len > 3.0 {
                m = [m[0] * 3.0 / len, m[1] * 3.0 / len];
            }
            [here[0] + m[0] * by, here[1] + m[1] * by]
        })
        .collect()
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The faces that cap a counter-clockwise polygon: the whole polygon when it
/// is convex, else ear-clipped triangles (indices into the outline).
fn cap_polygons(ccw: &[[f64; 2]]) -> Vec<Vec<usize>> {
    let n = ccw.len();
    if (0..n).all(|i| turn(ccw[i], ccw[(i + 1) % n], ccw[(i + 2) % n]) >= 0.0) {
        return vec![(0..n).collect()];
    }
    let inside = |p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]| turn(a, b, p) > 0.0 && turn(b, c, p) > 0.0 && turn(c, a, p) > 0.0;
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let size = left.len();
        let corner = |at: usize| [left[(at + size - 1) % size], left[at], left[(at + 1) % size]];
        let ear = (0..size).find(|&at| {
            let [prev, here, next] = corner(at);
            turn(ccw[prev], ccw[here], ccw[next]) > 0.0
                && !left.iter().any(|&k| k != prev && k != here && k != next && inside(ccw[k], ccw[prev], ccw[here], ccw[next]))
        });
        // A degenerate outline has no clean ear; take the first corner so the cap still closes.
        let at = ear.unwrap_or(0);
        out.push(corner(at).to_vec());
        left.remove(at);
    }
    out.push(left);
    out
}
