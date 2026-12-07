//! Multires sculpt levels and seeded strokes.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::multires::{Level, Stroke};
use genos_meshkernel::primitives;

fn stroke(seed: u64) -> Stroke {
    Stroke {
        kind: Brush::Draw,
        path: vec![[-0.4, 0.5, 0.5], [0.4, 0.5, 0.5]],
        radius: 0.2,
        strength: [0.02, 0.0],
        spacing: 0.25,
        jitter: 0.3,
        seed,
        on_surface: true,
        delta: [0.0; 3],
        mirror: None,
        project: None,
        tip: genos_meshkernel::tip::Tip::default(),
        value: None,
    }
}

#[test]
fn a_level_subdivides_and_reports_both_levels() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let info = mesh.multires_add(2);
    let Ok(info) = info else {
        assert_eq!(format!("{info:?}"), "ok");
        return;
    };
    assert_eq!((info.low_faces, info.high_faces), (6, 96));
    assert_eq!(info.active, Level::High);
    assert_eq!(mesh.model.faces.len(), 96);
    assert!(mesh.multires_add(4).is_err(), "4 levels at most");
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert!(mesh.multires_add(1).is_err(), "raise from the high level");
}

#[test]
fn sculpted_detail_follows_a_low_level_edit() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(3).is_ok());
    assert!(mesh
        .brush(Brush::Inflate, [0.0, 0.5, 0.0], 0.3, 0.05, [0.0; 3])
        .is_ok());
    let sculpted = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!(sculpted > 0.04, "{sculpted}");
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert_eq!(mesh.model.faces.len(), 6);
    let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.translate_vertices(&ids, [2.0, 0.0, 0.0]).is_ok());
    assert!(mesh.multires_level(Level::High).is_ok());
    let min_x = mesh
        .model
        .vertices
        .values()
        .map(|p| p[0])
        .fold(f64::MAX, f64::min);
    assert!(min_x > 1.0, "the high level moved with the low: {min_x}");
    let kept = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!((kept - sculpted).abs() < 1e-9, "{kept} vs {sculpted}");
}

/// The sculpted high level's vertex positions, as sortable bit patterns.
fn positions(mesh: &genos_meshkernel::Mesh) -> std::collections::BTreeSet<[u64; 3]> {
    mesh.model
        .vertices
        .values()
        .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
        .collect()
}

/// A new part added on the low level comes up subdivided, and the sculpt on
/// the rest is carried over bit for bit; an extrude keeps the detail away
/// from the edit.
#[test]
fn a_low_topology_edit_reprojects_the_detail_on_the_way_back_up() {
    let mut mesh = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
    assert!(mesh.multires_add(1).is_ok());
    let _ = mesh.brush(Brush::Inflate, [0.0, 1.0, 0.0], 0.5, 0.05, [0.0; 3]);
    let sculpted = positions(&mesh);
    let offset = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!(mesh.multires_level(Level::Low).is_ok());
    let mut eye = primitives::uv_sphere(0.2, 12, 8).unwrap_or_default();
    let ids: Vec<u64> = eye.model.vertices.keys().copied().collect();
    let _ = eye.translate_vertices(&ids, [3.0, 0.0, 0.0]);
    let _ = mesh.append(&eye);
    let up = mesh.multires_level(Level::High);
    assert!(up.is_ok(), "{up:?}");
    let now = positions(&mesh);
    assert!(
        sculpted.is_subset(&now),
        "every sculpted vertex is where it was"
    );
    assert!(
        now.len() > sculpted.len(),
        "the new part came up subdivided"
    );
    let kept = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!((kept - offset).abs() < 1e-12);
    // An extrude on the far side: the top's detail survives.
    assert!(mesh.multires_level(Level::Low).is_ok());
    let bottom = mesh
        .model
        .faces
        .iter()
        .find(|(_, c)| c.iter().all(|v| mesh.model.vertices[v][1] < -0.8))
        .map_or(0, |(f, _)| *f);
    assert!(mesh.extrude_faces(&[bottom], 0.2).is_ok());
    assert!(mesh.multires_level(Level::High).is_ok());
    let kept = mesh.multires_info().map_or(0.0, |i| i.max_offset);
    assert!((kept - offset).abs() < 1e-12, "{kept} vs {offset}");
}

#[test]
fn apply_keeps_the_high_level() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(1).is_ok());
    assert!(mesh.multires_level(Level::Low).is_ok());
    assert!(mesh.multires_apply().is_ok());
    assert_eq!(mesh.model.faces.len(), 24);
    assert!(mesh.multires.is_none());
}

#[test]
fn strokes_repeat_for_a_seed_and_differ_between_seeds() {
    let run = |seed: u64| {
        let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
        let _ = mesh.multires_add(3);
        let dabs = mesh.brush_stroke(&stroke(seed)).map_or(0, |(d, _)| d);
        (dabs, mesh.model.vertices)
    };
    let (dabs, a) = run(7);
    let (_, b) = run(7);
    let (_, c) = run(8);
    assert_eq!(
        dabs, 17,
        "0.8 long at 0.05 spacing is 16 steps and the start"
    );
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn a_mirrored_stroke_matches_the_same_stroke_drawn_on_both_sides() {
    let base = || primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    let one_side = Stroke {
        path: vec![[0.3, 0.4, 0.8], [0.5, 0.2, 0.8]],
        kind: Brush::Grab,
        delta: [0.05, 0.0, 0.05],
        jitter: 0.0,
        mirror: None,
        ..stroke(3)
    };
    let mut by_hand = base();
    let _ = by_hand.brush_stroke(&one_side);
    let _ = by_hand.brush_stroke(&Stroke {
        path: vec![[-0.3, 0.4, 0.8], [-0.5, 0.2, 0.8]],
        delta: [-0.05, 0.0, 0.05],
        ..one_side.clone()
    });
    let mut mirrored = base();
    let applied = mirrored.brush_stroke(&Stroke {
        mirror: Some(0),
        ..one_side.clone()
    });
    let worst = by_hand
        .model
        .vertices
        .iter()
        .filter_map(|(id, p)| {
            let q = mirrored.model.vertices.get(id)?;
            Some((0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f64::max))
        })
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "mirror matches two strokes: {worst}");
    // Jittered too, the result stays symmetric about x: each vertex has a
    // partner at -x. (Off the surface: snapping to the nearest triangle
    // follows each quad's diagonal, which isn't mirrored.)
    let mut mirrored = base();
    let _ = mirrored.brush_stroke(&Stroke {
        mirror: Some(0),
        jitter: 0.3,
        on_surface: false,
        ..one_side.clone()
    });
    let moved: Vec<[f64; 3]> = mirrored.model.vertices.values().copied().collect();
    for p in &moved {
        assert!(
            moved.iter().any(|q| (q[0] + p[0]).abs() < 1e-9
                && (q[1] - p[1]).abs() < 1e-9
                && (q[2] - p[2]).abs() < 1e-9),
            "no mirror partner for {p:?}"
        );
    }
    assert!(matches!(applied, Ok((dabs, _)) if dabs > 2));
    let refused = base().brush_stroke(&Stroke {
        mirror: Some(3),
        ..one_side
    });
    assert!(refused.is_err());
}

/// Strokes in a row give the same surface whether the brush index is kept
/// from the last stroke or built afresh, including after an edit between
/// strokes that the kept index did not see.
#[test]
fn a_kept_brush_index_matches_a_fresh_one() {
    let mut base = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let _ = base.brush_stroke(&stroke(1));
    let mut kept = genos_meshkernel::Mesh::from_model(base.model.clone());
    let mut fresh = genos_meshkernel::Mesh::from_model(base.model.clone());
    for seed in 2..5 {
        if seed == 3 {
            for m in [&mut kept, &mut fresh] {
                if let Some(p) = m.model.vertices.values_mut().find(|p| p[1] > 0.45) {
                    p[1] += 0.05;
                }
            }
        }
        let _ = kept.brush_stroke(&stroke(seed));
        fresh = genos_meshkernel::Mesh::from_model(fresh.model.clone());
        let _ = fresh.brush_stroke(&stroke(seed));
    }
    assert_eq!(kept.model.vertices, fresh.model.vertices);
}

fn smoothing(kind: Brush, strength: f64, spacing: f64) -> Stroke {
    Stroke { kind, path: vec![[-0.2, 0.5, 0.0], [0.2, 0.5, 0.0]], radius: 0.15, strength: [strength, strength], spacing, jitter: 0.0, ..stroke(0) }
}

fn most_off_radius(mesh: &genos_meshkernel::Mesh, r: f64) -> f64 {
    mesh.model.vertices.values().map(|p| ((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - r).abs()).fold(0.0, f64::max)
}

/// Dense full-strength Taubin dabs keep a smooth sphere smooth (they used
/// to grow the shortest waves into lumps along the stroke).
#[test]
fn a_dense_taubin_stroke_stays_smooth() {
    let mut mesh = primitives::uv_sphere(0.5, 64, 48).unwrap_or_default();
    for _ in 0..3 {
        assert!(mesh.brush_stroke(&smoothing(Brush::Taubin, 1.0, 0.04)).is_ok());
    }
    let off = most_off_radius(&mesh, 0.5);
    assert!(off < 0.01, "{off}");
}

/// Smooth strength above 1 is that many passes per dab: a bump flattens
/// further at strength 6 than at 1.
#[test]
fn smooth_strength_above_one_takes_more_passes() {
    let bumped = || {
        let mut mesh = primitives::uv_sphere(0.5, 64, 48).unwrap_or_default();
        let bump = Stroke { kind: Brush::Draw, path: vec![[0.0, 0.5, 0.0]], radius: 0.08, strength: [0.02, 0.02], jitter: 0.0, ..stroke(0) };
        assert!(mesh.brush_stroke(&bump).is_ok());
        mesh
    };
    let mut once = bumped();
    let mut six = bumped();
    assert!(once.brush_stroke(&smoothing(Brush::Smooth, 1.0, 0.25)).is_ok());
    assert!(six.brush_stroke(&smoothing(Brush::Smooth, 6.0, 0.25)).is_ok());
    let relief = |m: &genos_meshkernel::Mesh| {
        let r = |p: &[f64; 3]| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        let peak = m.model.vertices.values().map(r).fold(0.0, f64::max);
        let ring: Vec<f64> = m.model.vertices.values().filter(|p| (p[1] / r(p)).acos() > 0.22 && (p[1] / r(p)).acos() < 0.26).map(r).collect();
        peak - ring.iter().sum::<f64>() / f64::from(u32::try_from(ring.len().max(1)).unwrap_or(1))
    };
    let (a, b) = (relief(&once), relief(&six));
    assert!(b < a * 0.8, "six passes {b} against one {a}");
}

/// A clay strip run along the rim of a thin disc, seen face on, moves the
/// near face only: the far face stays put instead of being pulled into a
/// fin, and dabs that only graze the silhouette are skipped.
#[test]
fn a_stroke_along_a_thin_rim_leaves_the_far_face() {
    let mut disc = primitives::uv_sphere(0.5, 96, 64).unwrap_or_default();
    for p in disc.model.vertices.values_mut() {
        p[2] *= 0.04;
    }
    let before = disc.model.vertices.clone();
    let rim = Stroke {
        kind: Brush::ClayStrips,
        path: vec![[-0.3, 0.44, 0.0], [0.0, 0.47, 0.0], [0.3, 0.44, 0.0]],
        radius: 0.06,
        strength: [0.004, 0.004],
        jitter: 0.0,
        project: Some([0.0, 0.0, 1.0]),
        ..stroke(0)
    };
    assert!(disc.brush_stroke(&rim).is_ok_and(|(d, _)| d > 0));
    let far = before
        .iter()
        .filter(|(_, p)| p[2] < -0.005)
        .map(|(v, p)| {
            let q = disc.model.vertices[v];
            ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt()
        })
        .fold(0.0, f64::max);
    assert!(far < 1e-9, "far face moved {far}");
}

#[test]
fn sculpted_bump_rotates_with_low_level_surface_normal() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(3).is_ok());
    // Sculpt a clear bump on the +Y face center.
    assert!(mesh
        .brush(Brush::Inflate, [0.0, 0.5, 0.0], 0.25, 0.06, [0.0; 3])
        .is_ok());
    // Find the peak sculpted vertex before rotation (top center, +Y normal).
    let rest_before = mesh.multires.as_ref().map_or_default(|m| m.rest.clone());
    let (peak_id, peak_disp_before) = mesh
        .model
        .vertices
        .iter()
        .filter_map(|(&id, &p)| {
            let r = rest_before.get(&id)?;
            let d = [p[0] - r[0], p[1] - r[1], p[2] - r[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            Some((id, d, len))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map_or((0, [0.0; 3]), |(id, d, _)| (id, d));
    let len_before = (peak_disp_before[0].powi(2)
        + peak_disp_before[1].powi(2)
        + peak_disp_before[2].powi(2))
    .sqrt();
    assert!(len_before > 0.04, "expected clear bump: {len_before}");
    assert!(
        peak_disp_before[1] / len_before > 0.99,
        "bump starts pointing along +Y: {peak_disp_before:?}"
    );

    // Switch to Low and rotate the whole low mesh +90 degrees around Z: (x, y, z) -> (-y, x, z).
    assert!(mesh.multires_level(Level::Low).is_ok());
    for p in mesh.model.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [-y, x, z];
    }

    // Switch back to High: the sculpted bump must now point along -X (the rotated normal).
    assert!(mesh.multires_level(Level::High).is_ok());
    let rest_after = mesh.multires.as_ref().map_or_default(|m| m.rest.clone());
    let p_after = mesh.model.vertices[&peak_id];
    let r_after = rest_after[&peak_id];
    let disp_after = [
        p_after[0] - r_after[0],
        p_after[1] - r_after[1],
        p_after[2] - r_after[2],
    ];
    let len_after =
        (disp_after[0].powi(2) + disp_after[1].powi(2) + disp_after[2].powi(2)).sqrt();
    assert!(
        (len_after - len_before).abs() < 1e-9,
        "bump magnitude preserved: {len_after} vs {len_before}"
    );
    let rotated_normal = [-1.0, 0.0, 0.0];
    let alignment = (disp_after[0] * rotated_normal[0]
        + disp_after[1] * rotated_normal[1]
        + disp_after[2] * rotated_normal[2])
        / len_after;
    assert!(
        alignment > 0.99,
        "rotated bump aligns with rotated normal (-X): alignment={alignment}, disp={disp_after:?}"
    );
}

#[test]
fn oblique_tangent_displacement_rotates_full_local_frame() {
    let mut mesh = primitives::cuboid([1.0, 2.0, 1.0]).unwrap_or_default();
    assert!(mesh.multires_add(2).is_ok());
    // Pick the vertex closest to the center of the +Y face and apply an oblique offset
    // with both tangential (+X, +Z) and normal (+Y) components.
    let target_id = mesh
        .model
        .vertices
        .iter()
        .min_by(|(_, a), (_, b)| {
            let da = a[0] * a[0] + (a[1] - 1.0).powi(2) + a[2] * a[2];
            let db = b[0] * b[0] + (b[1] - 1.0).powi(2) + b[2] * b[2];
            da.total_cmp(&db)
        })
        .map_or(0, |(&id, _)| id);
    let offset = [0.03, 0.05, -0.02];
    if let Some(p) = mesh.model.vertices.get_mut(&target_id) {
        p[0] += offset[0];
        p[1] += offset[1];
        p[2] += offset[2];
    }

    // Rotate low level +90 degrees around Z: (x, y, z) -> (-y, x, z).
    assert!(mesh.multires_level(Level::Low).is_ok());
    for p in mesh.model.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [-y, x, z];
    }
    assert!(mesh.multires_level(Level::High).is_ok());

    let rest = mesh.multires.as_ref().map_or_default(|m| m.rest.clone());
    let p = mesh.model.vertices[&target_id];
    let r = rest[&target_id];
    let got = [p[0] - r[0], p[1] - r[1], p[2] - r[2]];
    let expected = [-offset[1], offset[0], offset[2]];
    let err = ((got[0] - expected[0]).powi(2)
        + (got[1] - expected[1]).powi(2)
        + (got[2] - expected[2]).powi(2))
    .sqrt();
    assert!(
        err < 1e-9,
        "full tangent frame rotated oblique offset: got={got:?}, expected={expected:?}, err={err}"
    );
}
