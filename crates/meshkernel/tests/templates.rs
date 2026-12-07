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

    let junk = mesh.junk_report(&BTreeSet::new(), 5.0, 100.0, 12, false)?;
    assert_eq!(junk.degenerate, 0, "junk degenerate: {}", junk.degenerate);
    assert_eq!(
        junk.folds, 0,
        "folds found: {} (worst: {:?})",
        junk.folds, junk.worst
    );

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
    assert_clean_quad_mesh(&head, 1, 1.8)?;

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
    assert_eq!(islands.len(), 1, "head must have 1 UV island");
    for [a, b] in head.seams() {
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
    assert_eq!(neck.len(), 24, "24-vertex neck seam ring");
    for &v in neck {
        let p = head.model.vertices[&v];
        assert!(p[1].abs() < 1e-6, "neck vertex at Y=0: {p:?}");
    }

    let closed_head = base_head(true)?;
    assert_clean_quad_mesh(&closed_head, 0, 1.8)?;
    assert_eq!(closed_head.islands(&[])?.len(), 1);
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
    assert!(
        head_json.len() < 1_000_000,
        "base_head.json size {} >= 1 MB",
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
