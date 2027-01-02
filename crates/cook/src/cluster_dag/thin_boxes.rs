use super::{dist_sq, hard_surface::Reduction, quantize_pos, MergedGroup};
use genos_mesh::MeshTriangle;
use std::collections::HashMap;

type Point = [f32; 3];
type Face = [usize; 3];

fn dot(a: Point, b: Point) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn normal(points: [Point; 3]) -> Point {
    MeshTriangle::flat(points, 0, false).normals[0]
}

struct Beam {
    faces: Vec<usize>,
    corners: [usize; 8],
    isolated: bool,
}

fn beam_geometry(
    points: &[Point],
    faces: &[Face],
    component: Vec<usize>,
    step: f32,
) -> Option<Beam> {
    let mut edges = HashMap::new();
    let start = faces[component[0]][0];
    for &f in &component {
        let face = faces[f];
        let n = normal(face.map(|i| points[i]));
        for i in 0..3 {
            let edge = (face[i], face[(i + 1) % 3]);
            edges.insert(edge, n).is_none().then_some(())?;
        }
    }
    let mut axes = Vec::new();
    for (&(a, b), &n) in &edges {
        let other = *edges.get(&(b, a))?;
        if a == start && dot(n, other).abs() < 0.001 {
            axes.push(b);
        }
    }
    let base = points[start];
    axes.sort_by(|&a, &b| {
        dist_sq(points[a], base)
            .total_cmp(&dist_sq(points[b], base))
            .then(a.cmp(&b))
    });
    let axes: [usize; 3] = axes.try_into().ok()?;
    let size = axes.map(|i| dist_sq(points[i], base).sqrt());
    if size[0] <= 4. * step || 5. * size[0] > size[2] {
        return None;
    }
    let basis =
        std::array::from_fn::<_, 3, _>(|k| delta(points[axes[k]], base).map(|x| x / size[k]));
    let project = |i: usize| basis.map(|axis| dot(axis, delta(points[i], base)));
    let mut corners = [usize::MAX; 8];
    for &f in &component {
        let mut mask = 0;
        let mut first = None;
        for i in faces[f] {
            let mut code = 0;
            for (k, x) in project(i).into_iter().enumerate() {
                if (x - size[k]).abs() <= step {
                    code |= 1 << k;
                } else if x.abs() > step {
                    return None;
                }
            }
            if corners[code] != usize::MAX && corners[code] != i {
                return None;
            }
            corners[code] = i;
            mask |= code ^ *first.get_or_insert(code);
        }
        if !matches!(mask, 3 | 5 | 6) {
            return None;
        }
    }
    if corners.contains(&usize::MAX) {
        return None;
    }
    let opposite = points[corners[7]];
    let center = std::array::from_fn(|k| base[k].midpoint(opposite[k]));
    for &id in &component {
        let triangle = faces[id].map(|i| points[i]);
        if dot(normal(triangle), delta(triangle[0], center)) <= 0. {
            return None;
        }
    }
    let isolated = faces.iter().enumerate().all(|(id, face)| {
        if component.contains(&id) {
            return true;
        }
        let projected = face.map(project);
        (0..3).any(|k| {
            projected.iter().all(|p| p[k] < -step)
                || projected.iter().all(|p| p[k] > size[k] + step)
        })
    });
    Some(Beam {
        faces: component,
        corners,
        isolated,
    })
}

fn pinches(beams: &[Beam], faces: &[Face], points: &[Point], step: f32) -> Vec<Option<usize>> {
    let mut ends = vec![None; beams.len()];
    let mut supports = vec![false; beams.len()];
    for (i, beam) in beams.iter().enumerate() {
        if beam.isolated {
            ends[i] = Some(0);
            continue;
        }
        for end in [0, 4] {
            let inside = |support: &Beam| {
                support.faces.iter().all(|&id| {
                    let triangle = faces[id].map(|v| points[v]);
                    let n = normal(triangle);
                    beam.corners[end..end + 4]
                        .iter()
                        .all(|&v| dot(n, delta(points[v], triangle[0])) < -4. * step)
                })
            };
            if let Some(j) = beams.iter().position(inside) {
                supports[j] = true;
                ends[i] = Some(end);
                break;
            }
        }
    }
    for (end, fixed) in ends.iter_mut().zip(supports) {
        if fixed {
            *end = None;
        }
    }
    ends
}

fn connected(
    start: usize,
    seen: &mut [bool],
    incident: &[Vec<usize>],
    faces: &[Face],
) -> Vec<usize> {
    let mut component = vec![start];
    seen[start] = true;
    let mut cursor = 0;
    while cursor < component.len() {
        for i in faces[component[cursor]] {
            for &f in &incident[i] {
                if !seen[f] {
                    seen[f] = true;
                    component.push(f);
                }
            }
        }
        cursor += 1;
    }
    component
}

fn enclosed_beams(
    points: &[Point],
    faces: &[Face],
    incident: &[Vec<usize>],
    locked: &[bool],
    step: f32,
) -> Vec<Beam> {
    let mut seen = vec![false; faces.len()];
    let mut beams = Vec::new();
    for seed in 0..faces.len() {
        if seen[seed] {
            continue;
        }
        let component = connected(seed, &mut seen, incident, faces);
        if component.len() != 12
            || component
                .iter()
                .any(|&f| faces[f].iter().any(|&i| locked[i]))
        {
            continue;
        }
        if let Some(beam) = beam_geometry(points, faces, component, step) {
            beams.push(beam);
        }
    }
    beams
}

pub(super) fn contract(
    group: &MergedGroup,
    origin: Point,
    step: f32,
    max_error: f32,
) -> Option<Reduction> {
    let mut ids = HashMap::new();
    let mut points = Vec::new();
    let mut locked = Vec::new();
    let mut vertices = Vec::new();
    for (v, &p) in group.positions.iter().enumerate() {
        let i = *ids.entry(quantize_pos(p, origin, step)).or_insert_with(|| {
            points.push(p);
            locked.push(false);
            points.len() - 1
        });
        locked[i] |= group.locks[v] || dist_sq(points[i], p) > 0.;
        vertices.push(i);
    }
    let triangles = group.indices.as_chunks::<3>().0;
    let mut incident = vec![Vec::new(); points.len()];
    let mut faces = Vec::new();
    for tri in triangles {
        let face = tri.map(|v| vertices[usize::try_from(v).unwrap_or_default()]);
        for i in face {
            incident[i].push(faces.len());
        }
        faces.push(face);
    }
    let mut reduced = points.clone();
    let mut skip = vec![false; faces.len()];
    let mut error = 0.0_f32;
    let beams = enclosed_beams(&points, &faces, &incident, &locked, step);
    for (beam, end) in beams.iter().zip(pinches(&beams, &faces, &points, step)) {
        let Some(end) = end else {
            continue;
        };
        let component = &beam.faces;
        let pairs = [end, end + 2].map(|k| (beam.corners[k], beam.corners[k + 1]));
        let mut bound = 0.0_f32;
        for (a, b) in pairs {
            let center = std::array::from_fn(|k| points[a][k].midpoint(points[b][k]));
            for i in [a, b] {
                reduced[i] = center;
                bound = bound.max(dist_sq(points[i], center).sqrt() + 2. * step);
            }
        }
        let mut removed = Vec::new();
        let valid = bound <= max_error
            && component.iter().all(|&f| {
                let next = faces[f].map(|i| reduced[i]);
                let [a, b, c] = next.map(|p| quantize_pos(p, origin, step));
                if a == b || b == c || c == a {
                    removed.push(f);
                    return true;
                }
                let n = normal(next);
                dot(n, normal(faces[f].map(|i| points[i]))) > 0.99
                    && triangles[f].iter().all(|&v| {
                        dot(n, group.normals[usize::try_from(v).unwrap_or_default()]) > 0.98
                    })
            });
        if !valid || removed.len() != 4 {
            for (a, b) in pairs {
                reduced[a] = points[a];
                reduced[b] = points[b];
            }
            continue;
        }
        for f in removed {
            skip[f] = true;
        }
        error = error.max(bound);
    }
    if error == 0. {
        return None;
    }
    let mut positions = group.positions.clone();
    for (p, i) in positions.iter_mut().zip(vertices) {
        if !locked[i] {
            *p = reduced[i];
        }
    }
    let indices = triangles
        .iter()
        .zip(skip)
        .filter_map(|(&tri, drop)| (!drop).then_some(tri))
        .flatten()
        .collect();
    Some(Reduction {
        positions,
        indices,
        error,
    })
}

#[cfg(test)]
fn beam(size: Point) -> MergedGroup {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for [a, b, c, d] in [
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ] {
        for tri in [[a, b, c], [a, c, d]] {
            let vertices = tri.map(|code| {
                std::array::from_fn(|i| if code & (1 << i) == 0 { 0. } else { size[i] })
            });
            positions.extend(vertices);
            normals.extend([normal(vertices); 3]);
        }
    }
    MergedGroup {
        positions,
        normals,
        uvs: vec![[0.; 2]; 36],
        attributes: vec![],
        locks: vec![false; 36],
        indices: (0..36).collect(),
    }
}

#[test]
fn distant_beam_is_closed_outward_and_within_budget() -> Result<(), &'static str> {
    let group = beam([0.1, 0.2, 3.]);
    let reduced = contract(&group, [0.; 3], 0.001, 0.06).ok_or("no beam reduction")?;
    assert_eq!(reduced.indices.len(), 24);
    assert!(reduced.error <= 0.06);
    let mut edges = std::collections::HashSet::new();
    for tri in reduced.indices.as_chunks::<3>().0 {
        let positions = tri.map(|v| reduced.positions[usize::try_from(v).unwrap_or_default()]);
        let n = normal(positions);
        assert!(dot(n, delta(positions[0], [0.05, 0.1, 1.5])) > 0.);
        let corners = positions.map(|p| quantize_pos(p, [0.; 3], 0.001));
        for k in 0..3 {
            let v = usize::try_from(tri[k]).map_err(|_| "bad index")?;
            assert!(dot(n, group.normals[v]) > 0.99);
            assert!(dist_sq(group.positions[v], positions[k]).sqrt() <= reduced.error);
            assert!(edges.insert((corners[k], corners[(k + 1) % 3])));
        }
    }
    assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
    Ok(())
}

#[test]
fn preserve_locked_open_touching_and_over_budget_boxes() {
    let mut group = beam([0.1, 0.2, 3.]);
    let keeps = |g: &MergedGroup| contract(g, [0.; 3], 0.001, 0.06).is_none();
    assert!(keeps(&beam([0.1; 3])));
    assert!(contract(&group, [0.; 3], 0.001, 0.04).is_none());
    group.locks[1] = true;
    assert!(keeps(&group));
    group.locks[1] = false;
    group
        .positions
        .extend([[0.05, 0.1, 3.], [0.05, 0.2, 4.], [0.05, 0., 4.]]);
    group.locks.extend([false; 3]);
    group.indices.extend([36, 37, 38]);
    assert!(keeps(&group));
    group.indices.truncate(33);
    assert!(keeps(&group));
}

#[test]
fn buried_end_stays_inside_an_unchanged_support() -> Result<(), &'static str> {
    let mut group = beam([0.1, 0.2, 3.]);
    let support = beam([4., 0.4, 0.4]);
    group.positions.extend(
        support
            .positions
            .iter()
            .map(|&[x, y, z]| [x - 2., y - 0.1, z - 0.2]),
    );
    group.normals.extend(support.normals);
    group.indices.extend(36..72);
    group.locks.extend([false; 36]);
    let reduced = contract(&group, [0.; 3], 0.001, 0.3).ok_or("buried end did not reduce")?;
    assert_eq!(reduced.indices.len(), 60);
    for (&p, &q) in group.positions.iter().zip(&reduced.positions) {
        if dist_sq(p, q) > 0. {
            assert!(q[0].abs() < 2. && (-0.1..0.3).contains(&q[1]) && q[2].abs() < 0.2);
        }
    }
    for p in &mut group.positions[36..] {
        p[1] += 0.15;
    }
    assert!(contract(&group, [0.; 3], 0.001, 0.3).is_none());
    Ok(())
}
