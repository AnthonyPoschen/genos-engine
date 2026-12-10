//! Tests for clean 100%-quad anatomical head & hand templates (`base_head`, `base_hand`),
//! committed assets under `assets/templates/`, and the `add_template` document command.

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use genos_json::parse;
use genos_meshcheck::{topology, uv};
use genos_meshkernel::document::Documents;
use genos_meshkernel::templates::{base_hand, base_head, Side};
use genos_meshkernel::views::Shading;
use genos_meshkernel::{raster, Mesh};

fn run(docs: &mut Documents, name: &str, json: &str) -> Result<genos_json::Value, String> {
    let cmd = parse(json)?;
    docs.execute(name, "test", &cmd, None)
}

fn assert_clean_quad_mesh(
    mesh: &Mesh,
    expected_boundary_loops: usize,
    max_stretch_p95: f64,
) -> Result<(), String> {
    assert!(!mesh.model.faces.is_empty(), "mesh has faces");
    assert!(
        mesh.model.faces.values().all(|c| c.len() == 4),
        "every face is a quad"
    );

    let topo = topology::check(&mesh.model);
    assert!(
        topo.non_manifold_edges.is_empty(),
        "non-manifold edges: {:?}",
        topo.non_manifold_edges
    );
    assert!(
        topo.degenerate_faces.is_empty(),
        "degenerate faces: {:?}",
        topo.degenerate_faces
    );
    assert!(
        topo.inconsistent_winding.is_empty(),
        "inconsistent winding: {:?}",
        topo.inconsistent_winding
    );
    assert!(
        topo.loose_vertices.is_empty(),
        "loose vertices: {:?}",
        topo.loose_vertices
    );
    assert!(
        topo.duplicate_faces.is_empty(),
        "duplicate faces: {:?}",
        topo.duplicate_faces
    );
    assert!(
        topo.missing_vertex_faces.is_empty(),
        "missing vertex faces: {:?}",
        topo.missing_vertex_faces
    );
    assert_eq!(
        topo.boundary_loops, expected_boundary_loops,
        "boundary loops: got {} expected {}",
        topo.boundary_loops, expected_boundary_loops
    );

    // The groove behind a standing ear turns the skin into the back of the ear
    // (about 25 degrees between them), past 100 degrees between two faces at
    // cage density. Judge the ear and the skin round it at 155
    // degrees (a crumpled rim still fails), the rest at 100.
    let mut ear_pts: Vec<[f64; 3]> = Vec::new();
    for name in ["ear_l", "ear_r"] {
        if let Some(part) = mesh.parts.get(name) {
            ear_pts.extend(part.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).copied()));
        }
    }
    // the ear and the skin within 1.5 cm of it (the groove under the helix)
    let ear_zone: BTreeSet<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| ear_pts.iter().any(|q| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2) < 0.015 * 0.015))
        .map(|(v, _)| *v)
        .collect();
    // The openings turn the skin into a cavity on purpose: the lids tuck back
    // into the socket behind the eyeball, the nostril rim rolls up into the
    // nose, and the lips meet at the mouth corner. Judge those at 155 degrees
    // too. The eyeballs are separate spheres.
    let mut ear_zone = ear_zone;
    ear_zone.extend(["eye_l_rim", "eye_r_rim", "nostril_l", "nostril_r", "nose", "lips", "eyeball_l", "eyeball_r"].iter().filter_map(|n| mesh.parts.get(*n)).flat_map(|p| p.vertices.iter().copied()));
    let rest: BTreeSet<u64> = mesh.model.vertices.keys().copied().filter(|v| !ear_zone.contains(v)).collect();
    let junk = mesh.junk_report(&rest, 5.0, 100.0, 12, false)?;
    assert_eq!(junk.degenerate, 0, "junk degenerate: {}", junk.degenerate);
    assert_eq!(
        junk.folds, 0,
        "folds found: {} (worst: {:?})",
        junk.folds, junk.worst
    );
    if !ear_zone.is_empty() {
        // 160 degrees: the collar of skin round the top of the ear root bends
        // 155 to 158 degrees between two faces at cage density (154.6 on the
        // 2026-12-09 ear); a crumpled rim goes past 170. The attachment loop
        // crossing loop B1 at the helix root folded 8 faces to 174.4 (#567).
        let ear = mesh.junk_report(&ear_zone, 5.0, 160.0, 12, false)?;
        assert_eq!(ear.degenerate, 0, "ear degenerate: {}", ear.degenerate);
        assert_eq!(ear.folds, 0, "ear folds past 160 deg: {} (worst: {:?})", ear.folds, ear.worst);
    }

    let uv_report = uv::check(&mesh.model, Some(1024.0));
    assert!(!uv_report.unmapped, "mesh must have UVs");
    assert!(
        uv_report.incomplete_faces.is_empty(),
        "incomplete UV faces: {}",
        uv_report.incomplete_faces.len()
    );
    assert!(
        uv_report.degenerate_faces.is_empty(),
        "degenerate UV faces: {}",
        uv_report.degenerate_faces.len()
    );
    assert_eq!(
        uv_report.out_of_range_faces, 0,
        "out of range UV faces: {}",
        uv_report.out_of_range_faces
    );
    assert_eq!(
        uv_report.mirrored_faces, 0,
        "mirrored UV faces: {}",
        uv_report.mirrored_faces
    );
    assert!(
        uv_report.stretch_p95 <= max_stretch_p95,
        "UV stretch_p95 {:.3} exceeds {max_stretch_p95:.2} (worst: {:?})",
        uv_report.stretch_p95,
        uv_report.worst
    );
    Ok(())
}

#[test]
fn base_head_open_and_closed_are_clean_quads_with_single_uv_island_and_landmarks(
) -> Result<(), String> {
    let head = base_head(false)?;
    // 1.9 for the head: each standing ear is its own island, a cup cut round
    // its root, along its free rim and down its back into the concha; the
    // cup still flattens with a little more stretch than the skin (1.80 before
    // the ears; 1.80 open and 1.89 closed with them).
    // 1.95 since 2026-12-09: the ears with their antihelix crura (p95 2.35
    // on their own) and the eye islands; the skin alone is 1.80.
    assert_clean_quad_mesh(&head, 1, 1.95)?;

    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_z, mut max_z) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in head.model.vertices.values() {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
        min_z = min_z.min(p[2]);
        max_z = max_z.max(p[2]);
    }
    assert!((min_x + max_x).abs() < 1e-6, "X symmetric: {min_x}..{max_x}");
    assert!(min_y.abs() < 1e-6, "neck base sits at Y=0: {min_y}");
    assert!(
        (0.20..=0.27).contains(&max_y),
        "head height in meters: {max_y}"
    );
    assert!(max_z > 0.10 && min_z < -0.07, "faces +Z: {min_z}..{max_z}");

    let islands = head.islands(&[])?;
    assert_eq!(islands.len(), 7, "head must have 7 UV islands: the head, each ear, each eyeball, and each eye socket's tuck behind its eyeball");
    // the tuck is hidden behind the eyeball, so its cut is not on the face
    let hidden: BTreeSet<u64> = ["eye_l_tuck", "eye_r_tuck"].iter().filter_map(|n| head.parts.get(*n)).flat_map(|p| p.vertices.iter().copied()).collect();
    for [a, b] in head.seams() {
        if hidden.contains(&a) && hidden.contains(&b) {
            continue;
        }
        let pa = head.model.vertices[&a];
        let pb = head.model.vertices[&b];
        assert!(
            pa[2] <= 0.01 && pb[2] <= 0.01,
            "UV seam must not touch the face: {pa:?} -- {pb:?}"
        );
    }

    for part in [
        "head",
        "eye_l_rim",
        "eye_r_rim",
        "nose",
        "lips",
        "jaw",
        "scalp",
        "neck_ring",
    ] {
        assert!(
            head.parts.get(part).is_some_and(|p| !p.vertices.is_empty()),
            "missing or empty part {part}"
        );
        assert!(
            head.groups.get(part).is_some_and(|g| !g.is_empty()),
            "missing or empty group {part}"
        );
    }

    let neck = &head.parts["neck_ring"].vertices;
    assert_eq!(neck.len(), 28, "28-vertex neck seam ring");
    for &v in neck {
        let p = head.model.vertices[&v];
        assert!(p[1].abs() < 1e-6, "neck vertex at Y=0: {p:?}");
    }

    let closed_head = base_head(true)?;
    assert_clean_quad_mesh(&closed_head, 0, 1.95)?;
    assert_eq!(closed_head.islands(&[])?.len(), 7);
    Ok(())
}

/// Largest face-normal second difference across rows on the broad cheek,
/// temple and jaw skin of the head, in degrees: for each quad, the two
/// neighbours across opposite edges give |n(prev) - 2 n(face) + n(next)|. A
/// row of faces turned against the rows around it shows as a band in flat and
/// smooth shading; this measure finds it where a height probe did not (the
/// earlier umbrella-curvature probe passed at 0.35 mm on a head whose band was
/// plainly visible).
fn cheek_band_degrees(head: &Mesh) -> (f64, [f64; 3]) {
    use std::collections::BTreeMap;
    let features: BTreeSet<u64> = ["eye_l_rim", "eye_r_rim", "lips", "nose"]
        .iter()
        .filter_map(|n| head.parts.get(*n))
        .flat_map(|p| p.vertices.iter().copied())
        .collect();
    let quads: BTreeMap<u64, &Vec<u64>> = head.model.faces.iter().filter(|(_, c)| c.len() == 4).map(|(f, c)| (*f, c)).collect();
    let normal = |c: &Vec<u64>| -> [f64; 3] {
        let mut n = [0.0; 3];
        for i in 0..4 {
            let a = head.model.vertices[&c[i]];
            let b = head.model.vertices[&c[(i + 1) % 4]];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let normals: BTreeMap<u64, [f64; 3]> = quads.iter().map(|(f, c)| (*f, normal(c))).collect();
    let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
    for (f, c) in &quads {
        for i in 0..4 {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            by_edge.entry([a.min(b), a.max(b)]).or_default().push(*f);
        }
    }
    let across = |f: u64, i: usize| -> Option<u64> {
        let c = quads[&f];
        let (a, b) = (c[i], c[(i + 1) % 4]);
        by_edge.get(&[a.min(b), a.max(b)])?.iter().copied().find(|g| *g != f)
    };
    let in_band = |c: &Vec<u64>| -> bool {
        if c.iter().any(|v| features.contains(v)) {
            return false;
        }
        let mut p = [0.0; 3];
        for v in c {
            for k in 0..3 {
                p[k] += head.model.vertices[v][k] / 4.0;
            }
        }
        let (x, y, z) = (p[0].abs(), p[1], p[2]);
        // the ear (64 mm long since 2026-12-09, ANSUR II) and the groove round it
        let ear = x > 0.068 && (0.08..0.165).contains(&y) && z < 0.005;
        // the eye, its socket and the lateral orbital rim: since 2026-12-09 the
        // lids sit in a socket under the brow, and the skin turns into it there
        let eye = (x - 0.032).abs() < 0.027 && (y - 0.134).abs() < 0.020 && z > 0.060;
        (0.03..0.085).contains(&x) && (0.025..0.17).contains(&y) && z > -0.035 && !ear && !eye
    };
    let mut worst: (f64, [f64; 3]) = (0.0, [0.0; 3]);
    for (f, c) in &quads {
        if !in_band(c) {
            continue;
        }
        for i in 0..2 {
            if let (Some(a), Some(b)) = (across(*f, i), across(*f, i + 2)) {
                let (na, nf, nb) = (normals[&a], normals[f], normals[&b]);
                let d: f64 = (0..3).map(|k| (na[k] - 2.0 * nf[k] + nb[k]).powi(2)).sum::<f64>().sqrt();
                if d.to_degrees() > worst.0 {
                    let mut p = [0.0; 3];
                    for v in *c {
                        for k in 0..3 {
                            p[k] += head.model.vertices[v][k] / 4.0;
                        }
                    }
                    worst = (d.to_degrees(), p);
                }
            }
        }
    }
    worst
}

#[test]
fn base_head_cheeks_have_no_band() -> Result<(), String> {
    // The old template turned a row of faces down under the lateral eye corner
    // (31.4 deg) and left a band from the eye to the ear.
    let (band, at) = cheek_band_degrees(&base_head(false)?);
    assert!(band < 20.0, "cheek band {band:.1} deg at {at:?}: a row of faces turns against its neighbours and reads as a band");
    Ok(())
}

/// Largest kink along the edge lines of the head after two Catmull-Clark
/// levels (the smooth surface the head stands for), in degrees, on the cheek,
/// temple and jaw skin away from the eyes, nose, lips and ears. At each
/// valence-4 vertex v on a mesh line a - v - b, the turn is the angle between
/// v - a and b - v; the kink is that turn less the mean of the turns at a and b
/// along the same line. A straight cage edge between two inset poles (the old
/// edge from the lateral eye corner to the ear root) leaves a run of kinked
/// vertices across the lines: the streak in a low side view.
fn subdivided_line_kink_degrees(head: &Mesh) -> Result<f64, String> {
    use std::collections::BTreeMap;
    let mut fine = head.clone();
    fine.subdivide(2, &[])?;
    let pos = &fine.model.vertices;
    let mut pairs: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
    for c in fine.model.faces.values() {
        if c.len() != 4 {
            continue;
        }
        for i in 0..4 {
            pairs.entry(c[i]).or_default().push((c[(i + 1) % 4], c[(i + 3) % 4]));
        }
    }
    let ring = |v: u64| -> Option<[u64; 4]> {
        let p = pairs.get(&v)?;
        if p.len() != 4 {
            return None;
        }
        let mut order = vec![p[0].0];
        while order.len() < 4 {
            let last = *order.last()?;
            let next = p.iter().find(|(_, prev)| *prev == last).map(|(n, _)| *n)?;
            if order.contains(&next) {
                return None;
            }
            order.push(next);
        }
        Some([order[0], order[1], order[2], order[3]])
    };
    let rings: BTreeMap<u64, [u64; 4]> = pos.keys().filter_map(|v| ring(*v).map(|r| (*v, r))).collect();
    let turn = |a: u64, v: u64, b: u64| -> f64 {
        let (pa, pv, pb) = (pos[&a], pos[&v], pos[&b]);
        let u = [pv[0] - pa[0], pv[1] - pa[1], pv[2] - pa[2]];
        let w = [pb[0] - pv[0], pb[1] - pv[1], pb[2] - pv[2]];
        let lu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt().max(1e-12);
        let lw = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt().max(1e-12);
        ((u[0] * w[0] + u[1] * w[1] + u[2] * w[2]) / (lu * lw)).clamp(-1.0, 1.0).acos().to_degrees()
    };
    let beyond = |prev: u64, v: u64| -> Option<u64> {
        let r = rings.get(&v)?;
        let i = r.iter().position(|x| *x == prev)?;
        Some(r[(i + 2) % 4])
    };
    let dist = |p: [f64; 3], c: [f64; 3]| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
    let in_region = |p: [f64; 3]| -> bool {
        let q = [p[0].abs(), p[1], p[2]];
        let skin = (0.035..0.08).contains(&q[0]) && (0.06..0.17).contains(&q[1]) && q[2] > -0.01;
        let away = [([0.032, 0.132, 0.086], 0.026), ([0.079, 0.122, -0.018], 0.03), ([0.0, 0.108, 0.108], 0.035), ([0.0, 0.072, 0.094], 0.04)]
            .iter()
            .all(|(c, r)| dist(q, *c) >= *r);
        skin && away
    };
    let mut worst: f64 = 0.0;
    for (v, r) in &rings {
        if pos[v][0] <= 0.0 || !in_region(pos[v]) {
            continue;
        }
        for (a, b) in [(r[0], r[2]), (r[1], r[3])] {
            if let (Some(a2), Some(b2)) = (beyond(*v, a), beyond(*v, b)) {
                worst = worst.max(turn(a, *v, b) - f64::midpoint(turn(a2, a, *v), turn(*v, b, b2)));
            }
        }
    }
    Ok(worst)
}

#[test]
fn base_head_side_has_no_streak_line() -> Result<(), String> {
    // The 7-column cage ran one straight edge from the lateral eye corner pole
    // to the ear root pole; it kinked the subdivided lines by 22.7 deg and
    // showed as a streak from the eye toward the ear. The temple column breaks
    // that edge.
    let kink = subdivided_line_kink_degrees(&base_head(false)?)?;
    assert!(kink < 18.0, "line kink {kink:.1} deg on the subdivided cheek and temple");
    Ok(())
}

/// Height, stand-off from the skull, backward lean and concha depth of the
/// left ear (`ear_l`), in metres and degrees.
fn ear_measures(head: &Mesh) -> Result<(f64, f64, f64, f64), String> {
    let part = head.parts.get("ear_l").ok_or("no ear_l part")?;
    let pts: Vec<[f64; 3]> = part.vertices.iter().filter_map(|v| head.model.vertices.get(v).copied()).collect();
    let (min_y, max_y) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let (min_z, max_z) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[2]), b.max(p[2])));
    let front: Vec<f64> = pts.iter().filter(|p| p[2] > max_z - 0.01).map(|p| p[0]).collect();
    let x_front = front.iter().sum::<f64>() / f64::from(u32::try_from(front.len().max(1)).unwrap_or(1));
    let x_back = pts.iter().filter(|p| p[2] < min_z + 0.01).map(|p| p[0]).fold(f64::MIN, f64::max);
    let standoff = (x_back - x_front).atan2(max_z - min_z).to_degrees();
    // lean: the long axis of the ear in the side view, from vertical
    let n = f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1));
    let (cy, cz) = (pts.iter().map(|p| p[1]).sum::<f64>() / n, pts.iter().map(|p| p[2]).sum::<f64>() / n);
    let (syy, szz, syz) = pts.iter().fold((0.0, 0.0, 0.0), |(a, b, c), p| {
        let (dy, dz) = (p[1] - cy, p[2] - cz);
        (a + dy * dy, b + dz * dz, c + dy * dz)
    });
    let angle = 0.5 * (2.0 * syz).atan2(syy - szz); // long axis from +y toward +z
    let lean = -angle.to_degrees();
    let crest = pts.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
    let floor = pts
        .iter()
        .filter(|p| (p[1] - cy).abs() < 0.012 && (p[2] - cz).abs() < 0.012)
        .map(|p| p[0])
        .fold(f64::MAX, f64::min);
    Ok((max_y - min_y, standoff, lean, crest - floor))
}

/// Shape of the left ear in the side view (y up, z forward): the width of its
/// upper half over the width of its lower half; how far its deepest point (the
/// concha floor) sits below and in front of the ear's middle; and how much
/// further the back third stands off the head than the front third.
fn ear_shape(head: &Mesh) -> Result<(f64, f64, f64, f64), String> {
    let part = head.parts.get("ear_l").ok_or("no ear_l part")?;
    let pts: Vec<[f64; 3]> = part.vertices.iter().filter_map(|v| head.model.vertices.get(v).copied()).collect();
    let n = f64::from(u32::try_from(pts.len().max(1)).unwrap_or(1));
    let (cy, cz) = (pts.iter().map(|p| p[1]).sum::<f64>() / n, pts.iter().map(|p| p[2]).sum::<f64>() / n);
    let (min_y, max_y) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let height = max_y - min_y;
    // the width of a band a quarter of the height above or below the middle
    let width = |upper: bool| {
        let at = if upper { cy + 0.25 * height } else { cy - 0.25 * height };
        let zs: Vec<f64> = pts.iter().filter(|p| (p[1] - at).abs() < 0.12 * height).map(|p| p[2]).collect();
        zs.iter().copied().fold(f64::MIN, f64::max) - zs.iter().copied().fold(f64::MAX, f64::min)
    };
    let floor = pts.iter().copied().fold([f64::MAX, 0.0, 0.0], |a, p| if p[0] < a[0] { p } else { a });
    let (min_z, max_z) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[2]), b.max(p[2])));
    // the highest point off the head in the front and the back thirds
    let lift = |front: bool| {
        pts.iter()
            .filter(|p| if front { p[2] > max_z - 0.3 * (max_z - min_z) } else { p[2] < min_z + 0.3 * (max_z - min_z) })
            .map(|p| p[0])
            .fold(f64::MIN, f64::max)
    };
    Ok((width(true) / width(false), cy - floor[1], floor[2] - cz, lift(false) - lift(true)))
}

#[test]
fn base_head_ear_is_shaped_like_an_ear() -> Result<(), String> {
    // The first standing ear (2026-12-09) was an oval dish with a closed rim
    // round it, like a satellite dish. The deep concha sits low and forward,
    // behind the tragus; the helix rolls over the top and back only, so the
    // front and the lobe lie near the head while the top and back stand off.
    // The upper half is about as wide as the lower half: the traced real ear
    // (assets/source/head/ear_lateral.csv) measures 0.86 at a 15 degree lean
    // (an earlier gate of 1.2 failed every real ear). The outline and the
    // ridges are gated against that tracing by
    // tools/character/head_template/ear_gate.py.
    let (top_over_bottom, floor_below, floor_forward, lift) = ear_shape(&base_head(false)?)?;
    assert!((0.8..=1.15).contains(&top_over_bottom), "upper half {top_over_bottom:.2} times as wide as the lower half");
    assert!(floor_below >= 0.003, "concha floor {floor_below:.4} m below the ear's middle");
    assert!(floor_forward >= 0.002, "concha floor {floor_forward:.4} m in front of the ear's middle");
    assert!(lift >= 0.008, "the back third stands {lift:.4} m further off the head than the front third");
    Ok(())
}

#[test]
fn base_head_ear_reads_as_an_ear() -> Result<(), String> {
    // The 2026-12-08 ear was a flat disc set into the side of the head (it
    // stood about 1 cm off the skull at most, with a 4 cm bowl). An ear is
    // about 6 cm tall (brow line to nose base), leans back about 15 degrees,
    // stands 20 to 30 degrees off the head and has a concha bowl inside a
    // helix rim.
    let (height, standoff, lean, concha) = ear_measures(&base_head(false)?)?;
    assert!((0.055..=0.070).contains(&height), "ear height {height:.3} m");
    assert!((18.0..=35.0).contains(&standoff), "ear stands {standoff:.1} deg off the head");
    assert!((8.0..=24.0).contains(&lean), "ear leans back {lean:.1} deg");
    assert!(concha >= 0.010, "concha {concha:.4} m deep under the rim");
    Ok(())
}

/// Write `assets/templates/base_head.json` and `base_hand.json` from the
/// generators after a template change:
/// `cargo test -p genos-meshkernel --test templates -- --ignored regenerate_template_assets`.
#[test]
#[ignore = "writes the committed template assets; run by hand after a template change"]
fn regenerate_template_assets() -> Result<(), String> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/templates");
    std::fs::write(dir.join("base_head.json"), base_head(false)?.save_text()).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("base_hand.json"), base_hand(Side::Right, false)?.save_text()).map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn base_hand_thumb_has_adult_proportions() -> Result<(), String> {
    // A relaxed adult thumb: the free thumb starts at the MCP about a third of
    // the way down the palm, and the tip rests beside the middle of the index
    // finger's proximal phalanx. The old template's thumb left the palm near the
    // wrist and reached past the index PIP joint.
    let hand = base_hand(Side::Right, false)?;
    let z_range = |part: &str| -> (f64, f64) {
        hand.parts[part].vertices.iter().map(|v| hand.model.vertices[v][2]).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
    };
    let (_, palm_end) = z_range("palm");
    let (index_base, index_tip) = z_range("index");
    let (_, thumb_tip) = z_range("thumb");
    let proximal_mid = index_base + 0.45 * 0.5 * (index_tip - index_base);
    assert!(
        (thumb_tip - proximal_mid).abs() < 0.012,
        "thumb tip z {thumb_tip:.3} should rest beside the index proximal phalanx middle z {proximal_mid:.3}"
    );
    assert!(thumb_tip < index_base + 0.45 * (index_tip - index_base), "thumb tip {thumb_tip:.3} reaches past the index PIP");
    assert!(palm_end > 0.08, "palm runs to the knuckles: {palm_end:.3}");
    Ok(())
}

#[test]
fn base_hand_right_left_and_closed_are_clean_quads() -> Result<(), String> {
    let right = base_hand(Side::Right, false)?;
    assert_clean_quad_mesh(&right, 1, 1.8)?;

    let (mut min_z, mut max_z) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in right.model.vertices.values() {
        min_z = min_z.min(p[2]);
        max_z = max_z.max(p[2]);
    }
    assert!(min_z.abs() < 1e-6, "wrist starts at Z=0: {min_z}");
    assert!(
        (0.17..=0.21).contains(&max_z),
        "adult male hand length ~19 cm: {max_z}"
    );
    for part in [
        "hand",
        "palm",
        "thumb",
        "index",
        "middle",
        "ring",
        "pinky",
        "wrist_ring",
    ] {
        assert!(
            right.parts.get(part).is_some_and(|p| !p.vertices.is_empty()),
            "missing or empty hand part {part}"
        );
    }
    assert_eq!(right.parts["wrist_ring"].vertices.len(), 24);

    let left = base_hand(Side::Left, false)?;
    assert_clean_quad_mesh(&left, 1, 1.8)?;
    let mean_x = |m: &Mesh, part: &str| -> f64 {
        let vs = &m.parts[part].vertices;
        vs.iter().map(|v| m.model.vertices[v][0]).sum::<f64>()
            / f64::from(u32::try_from(vs.len()).unwrap_or(1))
    };
    assert!(mean_x(&right, "thumb") > 0.03);
    assert!(mean_x(&left, "thumb") < -0.03);
    assert!((mean_x(&right, "thumb") + mean_x(&left, "thumb")).abs() < 1e-6);

    let closed_hand = base_hand(Side::Right, true)?;
    assert_clean_quad_mesh(&closed_hand, 0, 1.8)?;
    Ok(())
}

#[test]
fn add_template_mcp_command_places_and_names_templates() -> Result<(), String> {
    let mut docs = Documents::new();
    docs.open("char", Mesh::new())?;

    let head_reply = run(
        &mut docs,
        "char",
        r#"{"command":"add_template","kind":"head","at":[0,1.5,0],"scale":1.0}"#,
    )?;
    assert!(
        head_reply
            .get("faces")
            .and_then(genos_json::Value::as_u64)
            .unwrap_or(0)
            >= 1000
    );

    let hand_r = run(
        &mut docs,
        "char",
        r#"{"command":"add_template","kind":"hand","side":"right","part":"hand_r","at":[-0.4,0.9,0]}"#,
    )?;
    assert!(
        hand_r
            .get("faces")
            .and_then(genos_json::Value::as_u64)
            .unwrap_or(0)
            >= 1000
    );

    let hand_l = run(
        &mut docs,
        "char",
        r#"{"command":"add_template","kind":"hand","side":"left","part":"hand_l","at":[0.4,0.9,0],"closed":true}"#,
    )?;
    assert!(
        hand_l
            .get("faces")
            .and_then(genos_json::Value::as_u64)
            .unwrap_or(0)
            >= 1000
    );

    let mesh = docs.value("char")?;
    assert!(mesh.parts.contains_key("head"));
    assert!(mesh.parts.contains_key("eye_l_rim"));
    assert!(mesh.parts.contains_key("hand_r"));
    assert!(mesh.parts.contains_key("hand_r_thumb"));
    assert!(mesh.parts.contains_key("hand_l"));
    assert!(mesh.parts.contains_key("hand_l_thumb"));
    Ok(())
}

#[test]
fn committed_template_assets_match_generators_and_render_cleanly() -> Result<(), String> {
    let head = base_head(false)?;
    let hand = base_hand(Side::Right, false)?;

    let head_json = head.save_text();
    let hand_json = hand.save_text();
    // 1.8 MB since the ears got real ear topology (2026-12-09: loops along the
    // helix, antihelix and concha, about 1,460 faces each); the UVs are most of
    // the file. It was 0.99 MB with the ring ears.
    assert!(
        head_json.len() < 1_800_000,
        "base_head.json size {} >= 1.8 MB",
        head_json.len()
    );
    assert!(
        hand_json.len() < 1_000_000,
        "base_hand.json size {} >= 1 MB",
        hand_json.len()
    );

    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/templates");
    let head_disk = std::fs::read_to_string(assets_dir.join("base_head.json"))
        .map_err(|e| format!("read base_head.json: {e}"))?;
    let hand_disk = std::fs::read_to_string(assets_dir.join("base_hand.json"))
        .map_err(|e| format!("read base_hand.json: {e}"))?;
    let head_loaded = Mesh::load_text(&head_disk)?;
    let hand_loaded = Mesh::load_text(&hand_disk)?;
    assert_eq!(head_loaded.model.faces.len(), head.model.faces.len());
    assert_eq!(hand_loaded.model.faces.len(), hand.model.faces.len());
    assert_eq!(head_loaded.model.vertices.len(), head.model.vertices.len());
    assert_eq!(hand_loaded.model.vertices.len(), hand.model.vertices.len());

    let out_dir = common::unique_temp_dir();
    let render_views = |mesh: &Mesh, prefix: &str, views: &[(&str, f64, f64, bool)]| -> Result<(), String> {
        for &(label, yaw, pitch, wire) in views {
            let cam = mesh.frame(&BTreeSet::new(), yaw, pitch);
            let mut rendered = mesh.render_shaded(&cam, 256, Shading::Studio);
            if wire {
                mesh.draw_wire(&cam, 256, &rendered.shaded, &mut rendered.rgb);
            }
            let png = raster::png(&rendered.rgb, 256, 256);
            let path = out_dir.join(format!("{prefix}_{label}.png"));
            std::fs::write(&path, &png).map_err(|e| format!("write {}: {e}", path.display()))?;
            assert!(png.len() > 1000, "non-empty render {}", path.display());
        }
        Ok(())
    };

    render_views(
        &head_loaded,
        "head",
        &[("front_clay", 0.0, 0.0, false), ("front_wire", 0.0, 0.0, true)],
    )?;
    render_views(
        &hand_loaded,
        "hand",
        &[("dorsal_clay", 0.0, 85.0, false), ("dorsal_wire", 0.0, 85.0, true)],
    )?;
    Ok(())
}
