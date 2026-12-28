//! Boundary selection, saved selections, shrinkwrap falloff, inset names
//! and the feature close-up.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn open() -> Documents {
    let mut docs = Documents::new();
    let mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    docs.open("c", mesh).ok();
    docs
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    let value = parse(command).unwrap_or(Value::Null);
    docs.execute("c", "agent", &value, None)
        .map_err(|e| format!("{e:?}"))
}

fn count(reply: &Value) -> f64 {
    let inner = reply.get("reply").unwrap_or(reply);
    inner
        .get("vertices")
        .and_then(Value::as_f64)
        .unwrap_or(-1.0)
}

#[test]
fn a_hole_rim_is_the_boundary_and_a_saved_selection_comes_back() {
    let mut docs = open();
    let cut = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-1,-1,0.2],"max":[1,1,1]},{"command":"select_delete"},{"command":"select_mode","mode":"vertex"}]"#;
    assert!(run(&mut docs, cut).is_ok());
    let rim =
        count(&run(&mut docs, r#"{"command":"select","by":"boundary"}"#).unwrap_or(Value::Null));
    assert!(rim > 0.0, "the rim is selected");
    assert!(run(&mut docs, r#"{"command":"select_boundary"}"#).is_err(), "select_boundary is select by boundary now");
    assert!(run(&mut docs, r#"{"command":"selection_save","name":"rim"}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"select","by":"none"}"#).is_ok());
    let back = count(
        &run(&mut docs, r#"{"command":"selection_load","name":"rim"}"#).unwrap_or(Value::Null),
    );
    assert!((back - rim).abs() < 0.5);
    assert!(run(&mut docs, r#"{"command":"selection_load","name":"nope"}"#).is_err());
}

#[test]
fn loading_an_edge_loop_in_face_mode_warns_and_stays_empty() {
    let mut docs = open();
    let cut = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-1,-1,0.2],"max":[1,1,1]},{"command":"select_delete"},{"command":"select_mode","mode":"edge"},{"command":"select","by":"boundary"},{"command":"selection_save","name":"rim"}]"#;
    assert!(run(&mut docs, cut).is_ok());
    assert!(run(&mut docs, r#"{"command":"select","by":"none"}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    let loaded = run(&mut docs, r#"{"command":"selection_load","name":"rim"}"#).unwrap_or(Value::Null);
    let inner = loaded.get("reply").unwrap_or(&loaded);
    assert_eq!(inner.get("faces").and_then(Value::as_u64), Some(0));
    assert_eq!(inner.get("edges").and_then(Value::as_u64), Some(0));
    let warning = inner.get("warning").and_then(Value::as_str).unwrap_or("");
    assert!(
        warning.contains("face mode") && warning.contains("edge") && warning.contains("rim"),
        "{warning}"
    );
    assert_eq!(inner.get("saved_mode").and_then(Value::as_str), Some("edge"));
    assert!(run(&mut docs, r#"{"command":"select_mode","mode":"edge"}"#).is_ok());
    let back = run(&mut docs, r#"{"command":"selection_load","name":"rim"}"#).unwrap_or(Value::Null);
    let inner = back.get("reply").unwrap_or(&back);
    assert!(inner.get("edges").and_then(Value::as_u64).unwrap_or(0) > 0);
    assert!(inner.get("warning").is_none(), "{inner:?}");
}

#[test]
fn inset_takes_thickness_or_amount_and_render_frames_a_feature() {
    let mut docs = open();
    let pick = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-1,-1,0.2],"max":[1,1,1]}]"#;
    assert!(run(&mut docs, pick).is_ok());
    assert!(run(&mut docs, r#"{"command":"select_inset","thickness":0.05}"#).is_ok());
    assert!(run(
        &mut docs,
        r#"{"command":"select_inset","region":true,"amount":0.02}"#
    )
    .is_ok());
    let png = common::unique_temp_dir().join("feature-closeup.png");
    let shot = format!(
        r#"{{"command":"render_view","frame":"feature","center":[0,0,0.5],"radius":0.2,"size":64,"png":"{}"}}"#,
        png.display()
    );
    assert!(run(&mut docs, &shot).is_ok());
    assert!(run(
        &mut docs,
        r#"{"command":"render_view","frame":"feature","size":64}"#
    )
    .is_err());
}

#[test]
fn shrinkwrap_with_falloff_carries_the_ring_around() {
    let mut mesh = primitives::uv_sphere(0.8, 24, 12).unwrap_or_default();
    let ball: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.add_part("ball", None, &ball, &[]).is_ok());
    let mut skin = primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default();
    for p in skin.model.vertices.values_mut() {
        *p = [p[0], p[2], 1.2];
    }
    let skin_ids = mesh.append(&skin).added_vertices;
    let at =
        |m: &genos_meshkernel::Mesh, v: &u64| m.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
    mesh.selection.vertices = skin_ids
        .iter()
        .copied()
        .filter(|v| at(&mesh, v)[0].hypot(at(&mesh, v)[1]) < 0.2)
        .collect();
    let near: Vec<u64> = skin_ids
        .iter()
        .copied()
        .filter(|v| (0.25..0.35).contains(&at(&mesh, v)[0].hypot(at(&mesh, v)[1])))
        .collect();
    assert_ne!(near.len(), 0);
    let before: f64 = near.iter().map(|v| at(&mesh, v)[2]).sum();
    assert!(mesh.shrinkwrap_blend("ball", 0.0, 0.5, None).is_ok());
    let after: f64 = near.iter().map(|v| at(&mesh, v)[2]).sum();
    assert!(after < before - 1e-3, "the ring around followed");
    assert!(mesh.shrinkwrap_blend("ball", 0.0, 0.0, None).is_err());
}

#[test]
fn shrinkwrap_along_a_direction_keeps_the_sideways_place() {
    let mut mesh = primitives::uv_sphere(1.0, 32, 16).unwrap_or_default();
    let ball: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.add_part("ball", None, &ball, &[]).is_ok());
    let mut patch = primitives::grid(0.1, 0.1, 1, 1).unwrap_or_default();
    for p in patch.model.vertices.values_mut() {
        *p = [p[0], 0.5 + p[2], 2.0];
    }
    let ids = mesh.append(&patch).added_vertices;
    mesh.selection.vertices = ids.iter().copied().collect();
    assert!(mesh
        .shrinkwrap_along("ball", 0.0, Some([0.0, 0.0, -1.0]))
        .is_ok());
    for v in &ids {
        let p = mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
        assert!((p[1] - 0.5).abs() < 0.06, "kept its height: {p:?}");
        assert!(
            (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() > 0.95,
            "on the ball"
        );
    }
    assert!(mesh
        .shrinkwrap_along("ball", 0.0, Some([0.0, 0.0, 0.0]))
        .is_err());
}

#[test]
fn a_sphere_selection_takes_three_radii_as_an_ellipsoid() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    let wide = r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.5,0.1,0.5]}"#;
    let reply = docs
        .execute("g", "agent", &parse(wide).unwrap_or(Value::Null), None)
        .unwrap_or(Value::Null);
    let wide_count = count(&reply);
    let round = r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":0.1}"#;
    let reply = docs
        .execute("g", "agent", &parse(round).unwrap_or(Value::Null), None)
        .unwrap_or(Value::Null);
    assert!(wide_count > 3.0 * count(&reply), "{wide_count}");
    let bad = r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.5,0,0.1]}"#;
    assert!(docs
        .execute("g", "agent", &parse(bad).unwrap_or(Value::Null), None)
        .is_err());
}

#[test]
fn the_outline_of_a_face_patch_is_its_border_loop() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default())
        .ok();
    let mut go = |text: &str| docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None);
    assert!(go(r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    assert!(
        go(r#"{"command":"select","by":"box","min":[-0.41,-1,-0.41],"max":[0.41,1,0.41]}"#).is_ok()
    );
    let rim = count(&go(r#"{"command":"select_outline"}"#).unwrap_or(Value::Null));
    assert!(
        (rim - 16.0).abs() < 0.5,
        "a 4 by 4 patch has a 16-vertex rim: {rim}"
    );
    let none = r#"[{"command":"select","by":"none"},{"command":"select_outline"}]"#;
    assert!(docs
        .execute("g", "agent", &parse(none).unwrap_or(Value::Null), None)
        .is_err());
}

#[test]
fn inset_relief_moves_opposite_panels_along_their_own_normals() -> Result<(), String> {
    for (region, relief) in [(false, -0.1), (true, 0.1)] {
        let mut docs = open();
        run(&mut docs, r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-1,-1,0.4],"max":[1,1,1]},{"command":"select","by":"box","op":"add","min":[-1,-1,-1],"max":[1,1,-0.4]}]"#)?;
        let before = docs.value("c")?.model.vertices.clone();
        run(&mut docs, &format!(
            r#"{{"command":"select_inset","thickness":0.2,"region":{region},"relief":{relief}}}"#
        ))?;
        let mesh = docs.value("c")?;
        assert_eq!(mesh.model.vertices.len(), 16);
        for (id, p) in &before {
            assert_eq!(mesh.model.vertices.get(id), Some(p));
        }
        for sign in [-1.0, 1.0] {
            let height = sign * (0.5 + relief);
            assert_eq!(mesh.model.vertices.values().filter(|p| (p[2] - height).abs() < 1e-9).count(), 4);
        }
        docs.undo("c", "agent")?;
        assert_eq!(docs.value("c")?.model.vertices, before);
    }
    Ok(())
}

#[test]
fn a_reversed_relief_rim_is_refused_without_changing_the_mesh() -> Result<(), String> {
    let mut docs = open();
    run(&mut docs, r#"{"command":"select","by":"ids","mode":"face","faces":[1]}"#)?;
    let before = docs.value("c")?.model.clone();
    let command = r#"{"command":"select_inset","region":true,"thickness":0.6,"relief":0.1}"#;
    assert!(run(&mut docs, command).is_err_and(|error| error.contains("rim face")));
    let after = &docs.value("c")?.model;
    assert_eq!(before.vertices, after.vertices);
    assert_eq!(before.faces, after.faces);
    Ok(())
}

#[test]
fn cylindrical_rim_uses_arc_length_and_radial_depth() -> Result<(), String> {
    // One side of the cube spans a quarter turn around Y.
    let mut docs = open();
    run(&mut docs, r#"{"command":"select","mode":"face","by":"box","min":[-1,-1,0.4],"max":[1,1,1]}"#)?;
    let before = docs.value("c")?.model.clone();
    for (axis,width) in [("[0,0,0]",0.1),("[0,1,0]",0.51),("[1,1,0]",0.1)] {
        let cmd = format!(r#"{{"command":"select_inset","region":true,"cylinder":{{"axis":{axis}}},"thickness":{width}}}"#);
        assert!(run(&mut docs,&cmd).is_err());
        assert_eq!(docs.value("c")?.model.vertices,before.vertices);
    }
    run(&mut docs, r#"{"command":"select_inset","region":true,"cylinder":{"axis":[0,-2,0]},"thickness":0.1,"relief":-0.04}"#)?;
    let after = &docs.value("c")?.model;
    assert_eq!(after.vertices.len(),12);
    let radius = 0.5_f64.sqrt();
    for (id, &[x,y,z]) in &after.vertices {
        if !before.vertices.contains_key(id) {
            assert!((y.abs()-0.4).abs()<1e-9);
            assert!((x.hypot(z)-radius+0.04).abs()<1e-9);
            assert!(((std::f64::consts::FRAC_PI_4-x.abs().atan2(z))*radius-0.1).abs()<1e-9);
        }
    }
    docs.undo("c","agent")?;
    assert_eq!(docs.value("c")?.model.faces,before.faces);
    Ok(())
}

#[test]
fn rounded_panel_follows_the_wall_and_preserves_radial_depth() -> Result<(), String> {
    let mut docs = open();
    run(&mut docs, r#"{"command":"select","mode":"face","by":"box","min":[-1,-1,0.4],"max":[1,1,1]}"#)?;
    let before = docs.value("c")?.model.clone();
    let cmd = r#"{"command":"select_inset","region":true,"cylinder":{"axis":[0,1,0]},"thickness":0.08,"relief":-0.03,"round_outline":1}"#;
    assert!(run(&mut docs, &cmd.replace("outline\":1", "outline\":9")).is_err());
    assert_eq!(docs.value("c")?.model.vertices, before.vertices);
    run(&mut docs, cmd)?;
    let after = &docs.value("c")?.model;
    assert_eq!(after.vertices.len(), 12);
    let radius = 0.5_f64.sqrt();
    for (id, &[x,y,z]) in &after.vertices {
        if z < 0.0 { continue; }
        let inner = !before.vertices.contains_key(id);
        let width = if inner { 0.08 } else { 0.0 };
        let depth = if inner { 0.03 } else { 0.0 };
        assert!((x.hypot(z) - radius + depth).abs() < 1e-9);
        assert!((y.abs() - 0.25 + width).abs() < 1e-9);
        assert!((x.abs().atan2(z) - std::f64::consts::FRAC_PI_8 + width/radius).abs() < 1e-9);
    }
    docs.undo("c", "agent")?;
    assert_eq!(docs.value("c")?.model.vertices, before.vertices);
    Ok(())
}

#[test]
fn a_panel_across_the_angle_seam_rounds_corners_but_keeps_side_midpoints() -> Result<(), String> {
    let mesh = primitives::lathe(&[[1.0, -1.0], [1.0, 0.0], [1.0, 1.0]], 12, false)?;
    let mut docs = Documents::new();
    docs.open("c", mesh).map_err(|e| format!("{e:?}"))?;
    run(&mut docs, r#"{"command":"select","mode":"face","by":"ids","faces":[6,7,18,19]}"#)?;
    run(&mut docs, r#"{"command":"select_inset","region":true,"cylinder":{"axis":[0,1,0]},"thickness":0.08,"relief":-0.03,"round_outline":1}"#)?;
    let model = &docs.value("c")?.model;
    let mut corners = 0;
    let mut midpoints = 0;
    for &[x, y, z] in model.vertices.values() {
        if x < -0.9 && (y.abs() - 0.75).abs() < 1e-9 {
            assert!((x.hypot(z) - 1.0).abs() < 1e-9);
            assert!((z.abs().atan2(-x) - std::f64::consts::FRAC_PI_8).abs() < 1e-9);
            corners += 1;
        }
        if (x + 1.0).abs() < 1e-9 && (y.abs() - 1.0).abs() < 1e-9 {
            midpoints += 1;
        }
    }
    assert_eq!((corners, midpoints), (4, 2));
    Ok(())
}
