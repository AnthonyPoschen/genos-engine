//! Hard-surface tools: lathe and prism primitives, imports
//! placed at a socket, hard-edged renders, and the M4 rifle's attachment slots.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::layers::Target;
use genos_meshkernel::parts::MaterialRef;
use genos_meshkernel::Mesh;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

fn empty(docs: &mut Documents, name: &str) {
    assert!(docs.open(name, starting_mesh(&json("{}")).unwrap_or_default()).is_ok());
}

fn described(docs: &mut Documents, name: &str) -> (u64, usize) {
    let said = run(docs, name, r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    let failures = said.get("failures").and_then(Value::as_array).map_or(usize::MAX, <[Value]>::len);
    (said.get("faces").and_then(Value::as_u64).unwrap_or(0), failures)
}

#[test]
fn a_lathe_turns_a_profile_into_a_closed_part_with_a_bore() {
    let mut docs = Documents::new();
    empty(&mut docs, "barrel");
    // A pole, a stepped outside, and a blind bore: 7 points, 16 steps round.
    let made = run(
        &mut docs,
        "barrel",
        r#"{"command":"add_primitive","part":"barrel","rotate":[90,0,0],"primitive":{"kind":"lathe","segments":16,
            "profile":[[0,0],[0.01,0],[0.01,0.05],[0.006,0.06],[0.006,0.1],[0.004,0.1],[0.004,0.02]]}}"#,
    );
    assert!(made.is_ok(), "{made:?}");
    let (faces, failures) = described(&mut docs, "barrel");
    assert_eq!((faces, failures), (16 * 6 + 1, 0), "a pole fan, five quad bands and the bore's floor, closed and wound one way");
    let mesh = docs.value("barrel").cloned().unwrap_or_default();
    let reach = mesh.model.vertices.values().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    assert!((reach - 0.1).abs() < 1e-9, "the profile's height runs along z after the turn: {reach}");

    empty(&mut docs, "ring");
    assert!(run(&mut docs, "ring", r#"{"command":"add_primitive","primitive":{"kind":"lathe","segments":12,"closed":true,"profile":[[0.02,0],[0.02,0.01],[0.015,0.01],[0.015,0]]}}"#).is_ok());
    assert_eq!(described(&mut docs, "ring"), (48, 0), "a closed profile is a ring with no caps");
    let flat = run(&mut docs, "ring", r#"{"command":"add_primitive","primitive":{"kind":"lathe","profile":[[0,0],[0,1]]}}"#);
    assert!(flat.is_err_and(|e| e.contains("axis")), "two points on the axis in a row are refused");
}

#[test]
fn a_prism_extrudes_a_concave_outline_and_rounds_its_cap_edges() {
    let mut docs = Documents::new();
    empty(&mut docs, "grip");
    let outline = "[[0,0],[0.06,0],[0.06,0.02],[0.03,0.02],[0.03,0.05],[0,0.05]]";
    assert!(run(&mut docs, "grip", &format!(r#"{{"command":"add_primitive","primitive":{{"kind":"prism","outline":{outline},"depth":0.02}}}}"#)).is_ok());
    assert_eq!(described(&mut docs, "grip"), (6 + 2 * 4, 0), "six sides and an L cut into four triangles each end");

    empty(&mut docs, "rounded");
    let bevelled = run(&mut docs, "rounded", &format!(r#"{{"command":"add_primitive","primitive":{{"kind":"prism","outline":{outline},"depth":0.02,"bevel":0.003,"segments":2}}}}"#));
    assert!(bevelled.is_ok(), "{bevelled:?}");
    assert_eq!(described(&mut docs, "rounded"), (6 * 5 + 2 * 4, 0), "two bevel bands at each end plus the side band");
    let mesh = docs.value("rounded").cloned().unwrap_or_default();
    let front: Vec<[f64; 3]> = mesh.model.vertices.values().copied().filter(|p| (p[2] - 0.01).abs() < 1e-9).collect();
    let low = front.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!((low - 0.003).abs() < 1e-9, "the cap is inset by the bevel width: {low}");
    let thick = run(&mut docs, "rounded", r#"{"command":"add_primitive","primitive":{"kind":"prism","outline":[[0,0],[1,0],[0,1]],"depth":0.02,"bevel":0.01}}"#);
    assert!(thick.is_err(), "a bevel of half the depth is refused");
}

#[test]
fn an_import_lands_at_a_socket_of_the_document() {
    let dir = common::unique_temp_dir();
    let path = dir.join("grip.json");
    let mut docs = Documents::new();
    empty(&mut docs, "grip");
    assert!(run(&mut docs, "grip", r#"{"command":"add_primitive","part":"grip","primitive":{"kind":"cuboid","size":[0.02,0.02,0.02]}}"#).is_ok());
    assert!(run(&mut docs, "grip", r#"{"command":"set_part_material","name":"grip","material":"polymer_black"}"#).is_ok());
    assert!(run(&mut docs, "grip", &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())).is_ok());

    empty(&mut docs, "rifle");
    assert!(run(&mut docs, "rifle", r#"{"command":"add_primitive","part":"body","primitive":{"kind":"cuboid","size":[0.03,0.03,0.6]}}"#).is_ok());
    assert!(run(&mut docs, "rifle", r#"{"command":"add_bone","name":"weapon","position":[0,0,0],"tail":[0,0,0.1]}"#).is_ok());
    assert!(run(&mut docs, "rifle", r#"{"command":"set_socket","name":"foregrip","bone":"weapon","position":[0,-0.015,0.2]}"#).is_ok());
    let placed = run(&mut docs, "rifle", &format!(r#"{{"command":"import_document","path":"{}","part":"foregrip_option","socket":"foregrip"}}"#, path.display()));
    assert!(placed.is_ok(), "{placed:?}");
    let mesh = docs.value("rifle").cloned().unwrap_or_default();
    let ids = mesh.part_vertices("grip", true).unwrap_or_default();
    let n = f64::from(u32::try_from(ids.len()).unwrap_or(1));
    let centre = ids.iter().filter_map(|v| mesh.model.vertices.get(v)).fold([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]);
    assert!((centre[1] + 0.015).abs() < 1e-9 && (centre[2] - 0.2).abs() < 1e-9, "the grip's origin is at the socket: {centre:?}");
    assert_eq!(mesh.parts.get("grip").and_then(|p| p.material.clone()), Some(MaterialRef::Name("polymer_black".into())), "the import keeps its material");
    assert!(run(&mut docs, "rifle", &format!(r#"{{"command":"import_document","path":"{}","part":"g2","socket":"nowhere"}}"#, path.display())).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hard_edged_render_splits_corners_and_keeps_curves_smooth() {
    let cube = starting_mesh(&json(r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#)).unwrap_or_default();
    assert_eq!(cube.split_hard_edges(40.0).model.vertices.len(), 24, "each cube corner splits into three, one per face");
    let tube = starting_mesh(&json(r#"{"primitive":{"kind":"cylinder","radius":0.5,"height":1,"segments":24}}"#)).unwrap_or_default();
    assert_eq!(tube.split_hard_edges(40.0).model.vertices.len(), 48 * 2, "the 15 degree side stays one group; only the cap rims split");
    let mut docs = Documents::new();
    assert!(docs.open("cube", cube).is_ok());
    let dir = common::unique_temp_dir();
    let png = dir.join("cube.png");
    let drawn = run(&mut docs, "cube", &format!(r#"{{"command":"render_view","yaw":30,"pitch":20,"size":64,"hard_edges":40,"png":"{}"}}"#, png.display()));
    assert!(drawn.is_ok_and(|r| r.get("backfacing").and_then(Value::as_u64) == Some(0)), "the split copy still faces out");
    assert!(run(&mut docs, "cube", r#"{"command":"render_view","size":16,"hard_edges":200}"#).is_err(), "an angle past 180 is refused");
    let _ = std::fs::remove_dir_all(dir);
}

/// The test rifle's slots: every option of every slot is an attachment document
/// that loads, and the rifle has a socket for each slot. Skips a clone
/// without the Git LFS bytes.
#[test]
fn every_rifle_slot_option_is_an_attachment_with_a_socket() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let rifle_path = root.join("assets/test/meshes/test_rifle.json");
    if std::fs::read_to_string(&rifle_path).map_or(true, |t| t.starts_with("version https://git-lfs")) {
        return;
    }
    let rifle = Mesh::load_file(&rifle_path).unwrap_or_default();
    let names: Vec<&str> = rifle.slots.keys().map(String::as_str).collect();
    assert_eq!(names, ["foregrip", "magazine", "muzzle", "optic", "rail_side"]);
    for slot in rifle.slots.values() {
        assert!(rifle.links.sockets.iter().any(|s| s.name == slot.name), "slot {} has no socket", slot.name);
        assert!(slot.active.is_some(), "slot {} has a default", slot.name);
        for option in &slot.options {
            let Target::Mesh(r) = &option.target else {
                assert!(matches!(option.target, Target::Mesh(_)), "{}/{} is not a mesh", slot.name, option.name);
                continue;
            };
            let attachment = Mesh::load_file(&root.join(&r.path));
            assert!(attachment.as_ref().is_ok_and(|m| !m.model.faces.is_empty()), "{}/{}: {}", slot.name, option.name, r.path);
            let materials = attachment.is_ok_and(|m| m.face_materials().len() == m.model.faces.len());
            assert!(materials, "{}/{}: every face has a material", slot.name, option.name);
        }
    }
}

#[test]
fn loft_adds_offset_ellipses_without_moving_the_existing_part() -> Result<(), String> {
    let mut docs = Documents::new();
    empty(&mut docs, "vase");
    run(&mut docs, "vase", r#"{"command":"add_primitive","part":"base","primitive":{"kind":"cuboid"}}"#)?;
    let base = docs.value("vase").cloned().unwrap_or_default();
    run(&mut docs, "vase", r#"{"command":"add_primitive","part":"neck","at":[1,0,0],
        "primitive":{"kind":"loft","segments":8,"sections":[[0,0,0,2,1],[1,2,-1,1,0.5],[3,3,0,1,1]]}}"#)?;
    assert_eq!(described(&mut docs, "vase"), (24, 0));
    let mesh = docs.value("vase").cloned().unwrap_or_default();
    for (id, point) in &base.model.vertices {
        assert_eq!(mesh.model.vertices.get(id), Some(point));
    }
    let neck = mesh.part_vertices("neck", true)?;
    assert_eq!(neck.len(), 24);
    for point in [[4.0, 1.0, -1.0], [3.0, 1.0, -0.5], [2.0, 1.0, -1.0], [3.0, 1.0, -1.5]] {
        assert!(neck.iter().any(|id| mesh.model.vertices[id].iter().zip(point).all(|(a, b)| (a - b).abs() < 1e-12)));
    }
    docs.undo("vase", "agent")?;
    assert_eq!(described(&mut docs, "vase"), (6, 0));
    Ok(())
}

#[test]
fn loft_refuses_bad_sections_before_adding_geometry() {
    let mut docs = Documents::new();
    empty(&mut docs, "vase");
    for (rows, segments, reason) in [
        ("[[0,0,0,1,1]]", 8, "sections"),
        ("[[0,0,0,1,1],[1,0,0,1]]", 8, "sections"),
        ("[[0,0,0,1,1],[1,0,0,-1,1]]", 8, "radius"),
        ("[[0,0,0,1,1],[0,1,0,1,1]]", 8, "height"),
        ("[[1,0,0,1,1],[0,1,0,1,1]]", 8, "height"),
        ("[[0,0,0,1,1],[1,0,0,1,1]]", 2, "segments"),
    ] {
        let cmd = format!(r#"{{"command":"add_primitive","primitive":{{"kind":"loft","sections":{rows},"segments":{segments}}}}}"#);
        let result = run(&mut docs, "vase", &cmd);
        assert!(matches!(&result, Err(e) if e.contains(reason)), "{result:?}");
        assert_eq!(described(&mut docs, "vase").0, 0);
    }
}

#[test]
fn loft_counts_both_caps_and_existing_faces_against_the_document_limit() -> Result<(), String> {
    let mut docs = Documents::new();
    empty(&mut docs, "cup");
    run(&mut docs, "cup", r#"{"command":"add_primitive","primitive":{"kind":"cuboid"}}"#)?;
    run(&mut docs, "cup", r#"{"command":"set_mesh_settings","max_faces":15}"#)?;
    let loft = r#"{"command":"add_primitive","primitive":{"kind":"loft","segments":8,"sections":[[0,0,0,1,1],[1,0,0,1,1]]}}"#;
    assert!(run(&mut docs, "cup", loft).is_err_and(|e| e.contains("max_faces")));
    assert_eq!(described(&mut docs, "cup"), (6, 0));
    run(&mut docs, "cup", r#"{"command":"set_mesh_settings","max_faces":16}"#)?;
    run(&mut docs, "cup", loft)?;
    assert_eq!(described(&mut docs, "cup"), (16, 0));
    Ok(())
}

#[test]
fn thin_prism_refines_without_moving_its_outline_or_leaving_cracks() -> Result<(), String> {
    let mut docs = Documents::new();
    empty(&mut docs, "strip");
    let build = |options: &str| format!(r#"{{"command":"add_primitive","part":"strip","primitive":{{"kind":"prism","outline":[[0,0],[1,0],[1,0.04],[0,0.04]],"depth":0.06{options}}}}}"#);
    let inspect = r#"{"command":"junk_report","part":"strip","sliver_deg":10,"fold_deg":160}"#;
    run(&mut docs, "strip", &build(""))?;
    let baseline = run(&mut docs, "strip", inspect)?;
    assert_eq!(baseline.get("slivers").and_then(Value::as_u64), Some(4));
    docs.undo("strip", "agent")?;
    let refused = run(&mut docs, "strip", &build(r#","min_angle_deg":10,"triangle_budget":12"#));
    assert!(refused.is_err_and(|e| e.contains("triangles")));
    assert_eq!(described(&mut docs, "strip").0, 0);
    run(&mut docs, "strip", &build(r#","min_angle_deg":10,"triangle_budget":256"#))?;
    let report = run(&mut docs, "strip", inspect)?;
    assert_eq!(report.get("clean").and_then(Value::as_bool), Some(true));
    let (faces, failures) = described(&mut docs, "strip");
    assert!(faces > 6 && failures == 0);
    let mesh = docs.value("strip")?;
    let triangles: usize = mesh.model.faces.values().map(|f| f.len() - 2).sum();
    assert!(triangles <= 256);
    assert_eq!(mesh.model.faces.values().filter(|ids| ids.len() == 4).count(), 2, "retain the two clean ends");
    let bounds = [[0.0, 1.0], [0.0, 0.04], [-0.03, 0.03]];
    for ids in mesh.model.faces.values() {
        assert!(bounds.iter().enumerate().any(|(axis, ends)| {
            ends.iter().any(|end| ids.iter().all(|v| (mesh.model.vertices[v][axis] - end).abs() < 1e-12))
        }), "every face lies on an original side");
    }
    docs.undo("strip", "agent")?;
    assert_eq!(described(&mut docs, "strip").0, 0);
    Ok(())
}

#[test]
fn a_long_lathed_span_keeps_quad_rings_and_refuses_an_impossible_budget() -> Result<(), String> {
    let make = |budget: u32| {
        starting_mesh(&json(&format!(r#"{{"primitive":{{"kind":"lathe","profile":[[1,-10],[1,10]],"segments":12,"min_angle_deg":10,"triangle_budget":{budget}}}}}"#)))
    };
    assert!(make(48).is_err_and(|e| e.contains("triangles")));
    let mesh = make(256)?;
    let quads = mesh.model.faces.values().filter(|f| f.len() == 4).count();
    assert!(quads > 12 && quads % 12 == 0);
    assert_eq!(mesh.model.faces.len(), quads + 2);
    let report = mesh.junk_report(&std::collections::BTreeSet::new(), 10.0, 160.0, 1, false)?;
    assert!(report.clean(), "{report:?}");
    Ok(())
}

#[test]
fn a_bent_strip_keeps_outward_quads_in_either_rail_order() -> Result<(), String> {
    for rows in [
        "[[0,0,2,0],[0,2,2,1],[1,4,3,3]]",
        "[[2,0,0,0],[2,1,0,2],[3,3,1,4]]",
    ] {
        let mut docs = Documents::new();
        empty(&mut docs, "arch");
        let cmd = format!(
            r#"{{"command":"add_primitive","part":"band","at":[0,0,3],"primitive":{{"kind":"strip","depth":2,"sections":{rows}}}}}"#
        );
        run(
            &mut docs,
            "arch",
            r#"{"command":"set_mesh_settings","max_faces":9}"#,
        )?;
        assert!(run(&mut docs, "arch", &cmd).is_err_and(|e| e.contains("max_faces")));
        run(
            &mut docs,
            "arch",
            r#"{"command":"set_mesh_settings","max_faces":10}"#,
        )?;
        run(&mut docs, "arch", &cmd)?;
        assert_eq!(described(&mut docs, "arch"), (10, 0));
        let mesh = docs.value("arch").cloned().unwrap_or_default();
        assert_eq!(mesh.part_vertices("band", true)?.len(), 12);
        let mut front = 0;
        for face in mesh.model.faces.values() {
            assert_eq!(face.len(), 4);
            let points: Vec<_> = face.iter().map(|id| mesh.model.vertices[id]).collect();
            if points.iter().all(|p| (p[2] - 4.0).abs() < 1e-12) {
                let area: f64 = points
                    .iter()
                    .zip(points.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                    .sum();
                assert!(area > 0.0, "the front quad faces +Z");
                front += 1;
            }
        }
        assert_eq!(front, 2);
        docs.undo("arch", "agent")?;
        assert_eq!(described(&mut docs, "arch").0, 0);
    }
    Ok(())
}

#[test]
fn a_strip_refuses_bad_cells_before_adding_geometry() {
    let mut docs = Documents::new();
    empty(&mut docs, "arch");
    for (rows, depth, reason) in [
        ("[[0,0,1,0]]", 1, "sections"),
        ("[[0,0,1,0],[0,1,1]]", 1, "sections[1]"),
        ("[[0,0,1,0],[0,1,1,1]]", 0, "depth"),
        ("[[0,0,1,0],[1,1,0,1]]", 1, "convex"),
        ("[[0,0,1,0],[0,1,0,1]]", 1, "convex"),
        ("[[0,0,4,0],[0,4,1,1]]", 1, "convex"),
        ("[[0,0,1,0],[0,2,1,2],[0,1,1,1]]", 1, "sections[1] and [2]"),
    ] {
        let cmd = format!(
            r#"{{"command":"add_primitive","primitive":{{"kind":"strip","depth":{depth},"sections":{rows}}}}}"#
        );
        let result = run(&mut docs, "arch", &cmd);
        assert!(
            matches!(&result, Err(e) if e.contains(reason)),
            "{result:?}"
        );
        assert_eq!(described(&mut docs, "arch").0, 0);
    }
}

#[test]
fn a_strip_bevel_clips_four_long_edges_and_keeps_both_end_caps_closed() -> Result<(), String> {
    for rows in [
        "[[0,0,6,0],[0,3,4,3],[1,6,4,6]]",
        "[[6,0,0,0],[4,3,0,3],[4,6,1,6]]",
    ] {
        let mut docs = Documents::new();
        empty(&mut docs, "band");
        let command = |bevel: &str| format!(
            r#"{{"command":"add_primitive","primitive":{{"kind":"strip","depth":4,"sections":{rows},"bevel":{bevel}}}}}"#
        );
        for (width, reason) in [("-1", "bevel"), ("2", "depth"), ("1.5", "sections[2]")] {
            assert!(run(&mut docs, "band", &command(width)).is_err_and(|e| e.contains(reason)));
        }
        run(&mut docs, "band", r#"{"command":"set_mesh_settings","max_faces":21}"#)?;
        assert!(run(&mut docs, "band", &command("1")).is_err_and(|e| e.contains("max_faces")));
        assert_eq!(described(&mut docs, "band").0, 0);
        run(&mut docs, "band", r#"{"command":"set_mesh_settings","max_faces":22}"#)?;
        run(&mut docs, "band", &command("1"))?;
        assert_eq!(described(&mut docs, "band"), (22, 0));
        let mesh = docs.value("band")?;
        assert!(mesh.model.faces.values().all(|f| f.len() == 4));
        assert_eq!(mesh.model.vertices.len(), 24);
        for z in [-1.0, 1.0] {
            for (x, height) in [(0.0, z), (1.0, 2.0*z), (5.0, 2.0*z), (6.0, z)] {
                assert!(mesh.model.vertices.values().any(|p| {
                    (p[0]-x).abs() + p[1].abs() + (p[2]-height).abs() < 1e-12
                }));
            }
        }
    }
    Ok(())
}
