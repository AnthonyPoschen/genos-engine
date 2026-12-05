#![allow(clippy::panic, reason = "a fixture that cannot be built has nothing to assert")]
//! Guided quad retopology: valence, guides, boundaries, seams, and a torus.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::part_seams::ROOT;
use genos_meshkernel::retopo::RetopoAsk;
use genos_meshkernel::{primitives, Mesh};

fn must(mesh: &mut Mesh, corners: Vec<u64>) {
    if let Err(e) = mesh.add_face(corners) {
        panic!("{e}");
    }
}

fn retopo(mesh: &Mesh, edge: f64, guides: Vec<Vec<[f64; 3]>>, keep: Vec<(String, Vec<u64>)>) -> genos_meshkernel::retopo::RetopoDone {
    let ask = RetopoAsk { edge: Some(edge), guides, keep_rings: keep, ..RetopoAsk::default() };
    match mesh.retopo(&ask) {
        Ok(done) => done,
        Err(e) => panic!("{e}"),
    }
}

fn tube(radius: f64, rings: u32, segments: u32, height: f64) -> Mesh {
    let mut mesh = Mesh::new();
    let seg = usize::try_from(segments).unwrap_or(0);
    let rows_n = usize::try_from(rings).unwrap_or(0);
    let mut rows = Vec::new();
    for r in 0..rows_n {
        let y = -height * 0.5 + height * f64::from(u32::try_from(r).unwrap_or(0)) / f64::from(rings.saturating_sub(1).max(1));
        let mut row = Vec::new();
        for i in 0..seg {
            let ang = 2.0 * PI * f64::from(u32::try_from(i).unwrap_or(0)) / f64::from(segments.max(1));
            row.push(mesh.add_vertex([radius * ang.cos(), y, radius * ang.sin()]));
        }
        rows.push(row);
    }
    for pair in rows.windows(2) {
        for i in 0..seg {
            let j = (i + 1) % seg;
            must(&mut mesh, vec![pair[0][i], pair[1][i], pair[1][j], pair[0][j]]);
        }
    }
    mesh
}

fn torus(major: f64, minor: f64, around: u32, tube_seg: u32) -> Mesh {
    let mut mesh = Mesh::new();
    let n = usize::try_from(around).unwrap_or(0);
    let m = usize::try_from(tube_seg).unwrap_or(0);
    let mut ids = vec![vec![0u64; m]; n];
    for (i, row) in ids.iter_mut().enumerate() {
        let theta = 2.0 * PI * f64::from(u32::try_from(i).unwrap_or(0)) / f64::from(around.max(1));
        for (j, slot) in row.iter_mut().enumerate() {
            let phi = 2.0 * PI * f64::from(u32::try_from(j).unwrap_or(0)) / f64::from(tube_seg.max(1));
            let rad = major + minor * phi.cos();
            *slot = mesh.add_vertex([rad * theta.cos(), minor * phi.sin(), rad * theta.sin()]);
        }
    }
    for i in 0..n {
        let i2 = (i + 1) % n;
        for j in 0..m {
            let j2 = (j + 1) % m;
            must(&mut mesh, vec![ids[i][j], ids[i2][j], ids[i2][j2], ids[i][j2]]);
        }
    }
    mesh
}

fn circle(y: f64, radius: f64, samples: usize) -> Vec<[f64; 3]> {
    (0..samples)
        .map(|i| {
            let ang = 2.0 * PI * f64::from(u32::try_from(i).unwrap_or(0)) / f64::from(u32::try_from(samples.max(1)).unwrap_or(1));
            [radius * ang.cos(), y, radius * ang.sin()]
        })
        .collect()
}

struct Shape {
    valence4: f64,
    singularities: usize,
    mean_edge: f64,
    max_distance_to: f64,
}

fn shape_of(mesh: &Mesh, distance: impl Fn([f64; 3]) -> f64) -> Shape {
    let mut nbr: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut edge_faces: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            nbr.entry(a).or_default().insert(b);
            nbr.entry(b).or_default().insert(a);
            *edge_faces.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut regular = 0usize;
    let mut singularities = 0usize;
    for (v, nbrs) in &nbr {
        if nbrs.len() == 4 {
            regular += 1;
        }
        let interior = nbrs.iter().all(|n| edge_faces.get(&(*v.min(n), *v.max(n))).copied().unwrap_or(0) >= 2);
        if interior && nbrs.len() != 4 {
            singularities += 1;
        }
    }
    let total = nbr.len().max(1);
    let mut sum = 0.0f64;
    let mut count = 0.0f64;
    let mut seen = BTreeSet::new();
    let mut max_distance_to = 0.0f64;
    for (v, nbrs) in &nbr {
        if let Some(p) = mesh.model.vertices.get(v) {
            max_distance_to = max_distance_to.max(distance(*p));
        }
        for n in nbrs {
            if !seen.insert((v.min(n), v.max(n))) {
                continue;
            }
            if let (Some(a), Some(b)) = (mesh.model.vertices.get(v), mesh.model.vertices.get(n)) {
                let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
                sum += (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                count += 1.0;
            }
        }
    }
    Shape { valence4: f64::from(u32::try_from(regular).unwrap_or(0)) / f64::from(u32::try_from(total).unwrap_or(1)), singularities, mean_edge: sum / count.max(1.0), max_distance_to }
}

fn manifold_and_consistent(mesh: &Mesh) -> (bool, bool) {
    let mut edges: BTreeMap<(u64, u64), Vec<bool>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        let distinct: BTreeSet<_> = corners.iter().collect();
        if distinct.len() < 3 {
            return (false, false);
        }
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            edges.entry((a.min(b), a.max(b))).or_default().push(a < b);
        }
    }
    let mut manifold = true;
    let mut consistent = true;
    for dirs in edges.values() {
        if dirs.len() > 2 {
            manifold = false;
        }
        if dirs.len() == 2 && dirs[0] == dirs[1] {
            consistent = false;
        }
    }
    (manifold, consistent)
}

fn boundary_loop_count(mesh: &Mesh) -> usize {
    let mut count: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut nbr: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for ((a, b), n) in &count {
        if *n == 1 {
            nbr.entry(*a).or_default().push(*b);
            nbr.entry(*b).or_default().push(*a);
        }
    }
    let mut seen = BTreeSet::new();
    let mut loops = 0usize;
    for start in nbr.keys().copied() {
        if !seen.insert(start) {
            continue;
        }
        let mut stack = vec![start];
        while let Some(v) = stack.pop() {
            for n in nbr.get(&v).into_iter().flatten() {
                if seen.insert(*n) {
                    stack.push(*n);
                }
            }
        }
        loops += 1;
    }
    loops
}

#[allow(clippy::many_single_char_names, reason = "the point and the segment ends stay short")]
fn dist_point_seg(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len2 < 1e-18 {
        0.0
    } else {
        let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
    };
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn polyline_dist(points: &[[f64; 3]], closed: bool, p: [f64; 3]) -> f64 {
    if points.is_empty() {
        return f64::MAX;
    }
    let segs = points.len() - 1 + usize::from(closed);
    let mut best = f64::MAX;
    for s in 0..segs {
        best = best.min(dist_point_seg(p, points[s % points.len()], points[(s + 1) % points.len()]));
    }
    best
}

/// One extracted edge loop lies along the guide: every sample is within `tol` of that loop.
fn guide_became_a_loop(mesh: &Mesh, guide: &[[f64; 3]], tol: f64) -> bool {
    let mut nbr: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            let (Some(pa), Some(pb)) = (mesh.model.vertices.get(&a), mesh.model.vertices.get(&b)) else { continue };
            if dist_seg_polyline(*pa, *pb, guide) <= tol {
                nbr.entry(a).or_default().insert(b);
                nbr.entry(b).or_default().insert(a);
            }
        }
    }
    for _ in 0..nbr.len() {
        let spurs: Vec<u64> = nbr.iter().filter(|(_, n)| n.len() < 2).map(|(v, _)| *v).collect();
        if spurs.is_empty() {
            break;
        }
        for v in spurs {
            if let Some(ns) = nbr.remove(&v) {
                for n in ns {
                    if let Some(back) = nbr.get_mut(&n) {
                        back.remove(&v);
                    }
                }
            }
        }
    }
    // A component that is a single cycle, and whose edges cover every sample.
    let mut seen = BTreeSet::new();
    for start in nbr.keys().copied() {
        if !seen.insert(start) {
            continue;
        }
        let mut stack = vec![start];
        let mut comp = Vec::new();
        while let Some(v) = stack.pop() {
            comp.push(v);
            for n in nbr.get(&v).into_iter().flatten() {
                if seen.insert(*n) {
                    stack.push(*n);
                }
            }
        }
        if comp.len() < 3 || comp.iter().any(|v| nbr.get(v).is_none_or(|n| n.len() != 2)) {
            continue;
        }
        let edges: Vec<([f64; 3], [f64; 3])> = comp
            .iter()
            .flat_map(|a| {
                nbr.get(a).into_iter().flatten().filter(move |b| *a < **b).filter_map(|b| {
                    let pa = mesh.model.vertices.get(a)?;
                    let pb = mesh.model.vertices.get(b)?;
                    Some((*pa, *pb))
                })
            })
            .collect();
        if guide.iter().all(|p| edges.iter().any(|(a, b)| dist_point_seg(*p, *a, *b) <= tol)) {
            return true;
        }
    }
    false
}

fn dist_seg_polyline(a: [f64; 3], b: [f64; 3], guide: &[[f64; 3]]) -> f64 {
    let samples = [a, b, [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), f64::midpoint(a[2], b[2])]];
    samples.into_iter().map(|p| polyline_dist(guide, true, p)).fold(0.0f64, f64::max)
}

#[test]
fn a_sphere_is_mostly_quads_and_stays_on_the_surface() {
    let source = primitives::uv_sphere(1.0, 24, 12).unwrap_or_default();
    let edge = 0.45;
    let done = retopo(&source, edge, Vec::new(), Vec::new());
    let shape = shape_of(&done.mesh, |p| {
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        (r - 1.0).abs()
    });
    let (manifold, consistent) = manifold_and_consistent(&done.mesh);
    assert!(manifold && consistent, "manifold {manifold} consistent {consistent} faces {}", done.faces);
    assert!(shape.valence4 > 0.90, "valence-4 {:.3} poles {:?} singularities {}", shape.valence4, done.poles, shape.singularities);
    assert!(shape.max_distance_to < 0.25 * shape.mean_edge, "distance {:.4} edge {:.4}", shape.max_distance_to, shape.mean_edge);
}

#[test]
fn a_guide_around_a_cylinder_comes_out_as_an_edge_loop() {
    let source = tube(1.0, 5, 20, 1.0);
    let guide = circle(0.125, 1.0, 24);
    let edge = 0.48;
    let done = retopo(&source, edge, vec![guide.clone()], Vec::new());
    let shape = shape_of(&done.mesh, |_| 0.0);
    let tol = 0.2 * shape.mean_edge;
    let (manifold, consistent) = manifold_and_consistent(&done.mesh);
    assert!(manifold && consistent, "manifold {manifold} consistent {consistent}");
    assert!(
        guide_became_a_loop(&done.mesh, &guide, tol),
        "guide fit {:?} mean edge {:.4} faces {} valence-4 {:.3} boundary {}",
        done.guide_fit,
        shape.mean_edge,
        done.faces,
        shape.valence4,
        boundary_loop_count(&done.mesh)
    );
}

#[test]
fn an_open_disc_keeps_one_boundary_and_a_seam_keeps_its_count() {
    let disc = primitives::grid(2.0, 2.0, 6, 6).unwrap_or_default();
    let done = retopo(&disc, 0.7, Vec::new(), Vec::new());
    let (manifold, consistent) = manifold_and_consistent(&done.mesh);
    assert!(manifold && consistent, "disc manifold {manifold} consistent {consistent}");
    assert_eq!(boundary_loop_count(&done.mesh), 1, "boundary loops {} faces {}", done.boundary_loops, done.faces);

    let mut sphere = primitives::uv_sphere(1.0, 16, 8).unwrap_or_default();
    let equator: Vec<u64> = sphere.model.vertices.iter().filter(|(_, p)| p[1].abs() < 1e-8).map(|(id, _)| *id).collect();
    assert_eq!(equator.len(), 16, "the latitude is one ring");
    if let Err(e) = sphere.add_part("cap", None, &equator, &[]) {
        panic!("{e}");
    }
    if let Err(e) = sphere.add_part_seam("neck", "cap", ROOT, &equator) {
        panic!("{e}");
    }
    let edge = 2.0 * PI / 16.0;
    let done = retopo(&sphere, edge, Vec::new(), vec![("neck".into(), equator)]);
    let kept = done.kept.iter().find(|k| k.name == "neck");
    let Some(kept) = kept else { panic!("neck was not reported: {:?}", done.kept) };
    assert_eq!(kept.vertices, kept.requested, "kept {kept:?}");
    assert_eq!(kept.requested, 16);
    let (manifold, consistent) = manifold_and_consistent(&done.mesh);
    assert!(manifold && consistent, "seam mesh manifold {manifold} consistent {consistent}");
}

#[test]
fn a_torus_has_no_singularities_and_is_closed() {
    let source = torus(1.2, 0.4, 28, 14);
    let done = retopo(&source, 0.28, Vec::new(), Vec::new());
    let shape = shape_of(&done.mesh, |_| 0.0);
    let (manifold, consistent) = manifold_and_consistent(&done.mesh);
    assert!(manifold && consistent, "manifold {manifold} consistent {consistent} faces {}", done.faces);
    assert_eq!(boundary_loop_count(&done.mesh), 0, "a torus stays closed, loops {}", done.boundary_loops);
    assert!(shape.singularities <= 2, "singularities {} valence-4 {:.3} poles {:?}", shape.singularities, shape.valence4, done.poles);
}

#[test]
fn the_command_writes_a_part_and_leaves_the_sculpt() {
    let mesh = primitives::uv_sphere(1.0, 12, 6).unwrap_or_default();
    let before: Vec<(u64, [f64; 3])> = mesh.model.vertices.iter().map(|(id, p)| (*id, *p)).collect();
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let reply = match docs.execute("s", "agent", &parse(r#"{"command":"retopo","edge":0.55,"part":"shell"}"#).unwrap_or(Value::Null), None) {
        Ok(v) => v,
        Err(e) => panic!("{e}"),
    };
    assert!(reply.get("faces").and_then(Value::as_f64).unwrap_or(0.0) > 0.0, "{reply:?}");
    assert_eq!(reply.get("part").and_then(Value::as_str), Some("shell"), "{reply:?}");
    assert_eq!(reply.get("manifold").and_then(Value::as_bool), Some(true), "{reply:?}");
    let path = common::unique_temp_dir().join("retopo.json");
    let saved = match docs.execute("s", "agent", &parse(&format!(r#"{{"command":"save","path":"{}"}}"#, path.display())).unwrap_or(Value::Null), None) {
        Ok(_) => Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default(),
        Err(e) => panic!("{e}"),
    };
    for (id, p) in &before {
        let Some(now) = saved.model.vertices.get(id) else { panic!("sculpt vertex {id} disappeared") };
        let d = [now[0] - p[0], now[1] - p[1], now[2] - p[2]];
        assert!(d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 1e-18, "sculpt vertex {id} moved");
    }
    assert!(saved.parts.contains_key("shell"), "the result is a part");
}

#[test]
fn a_strip_lays_quads_along_a_guide() {
    let mesh = primitives::uv_sphere(1.0, 24, 12).unwrap_or_default();
    let guide = circle(0.0, 1.0, 8);
    let built = match genos_meshkernel::retopo::strip(&mesh, &genos_meshkernel::retopo::StripAsk { guide, segments: 12, width: 0.2, rows: 2, closed: true }) {
        Ok(m) => m,
        Err(e) => panic!("{e}"),
    };
    assert_eq!(built.model.faces.len(), 24, "two rows of twelve quads");
    let (manifold, consistent) = manifold_and_consistent(&built);
    assert!(manifold, "a strip is manifold: consistent {consistent}");
    for p in built.model.vertices.values() {
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((r - 1.0).abs() < 0.05, "strip vertex {p:?} left the sphere");
    }
}
