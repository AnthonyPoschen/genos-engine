//! Hard-surface tools: lathe and prism primitives, part materials, imports
//! placed at a socket, hard-edged renders, and the M4 rifle's attachment slots.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::layers::Target;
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
fn a_part_material_is_inherited_and_survives_both_file_formats() {
    let dir = common::unique_temp_dir();
    let mut docs = Documents::new();
    empty(&mut docs, "rifle");
    assert!(run(&mut docs, "rifle", r#"{"command":"add_primitive","part":"upper","primitive":{"kind":"cuboid","size":[0.03,0.04,0.2]}}"#).is_ok());
    assert!(run(&mut docs, "rifle", r#"{"command":"add_primitive","part":"rail","primitive":{"kind":"cuboid","size":[0.02,0.005,0.2]},"at":[0,0.022,0]}"#).is_ok());
    assert!(run(&mut docs, "rifle", r#"{"command":"set_part_parent","name":"rail","parent":"upper"}"#).is_ok());
    let set = run(&mut docs, "rifle", r#"{"command":"set_part_material","name":"upper","material":"anodized_aluminium"}"#).unwrap_or(Value::Null);
    assert_eq!(set.get("material").and_then(Value::as_str), Some("anodized_aluminium"));
    let child = run(&mut docs, "rifle", r#"{"command":"part","name":"rail"}"#).unwrap_or(Value::Null);
    assert_eq!(child.get("material").and_then(Value::as_str), Some("anodized_aluminium"), "a child takes its parent's material");
    assert!(run(&mut docs, "rifle", r#"{"command":"set_part_material","name":"upper","material":"Anodized Aluminium"}"#).is_err(), "a name is lower_snake_case");

    for file in ["rifle.json", "rifle.gmesh"] {
        let path = dir.join(file);
        assert!(run(&mut docs, "rifle", &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())).is_ok());
        let back = Mesh::load_file(&path).unwrap_or_default();
        assert_eq!(back.parts.get("upper").and_then(|p| p.material.as_deref()), Some("anodized_aluminium"), "{file}");
        assert_eq!(back.part_material("rail"), Some("anodized_aluminium"), "{file}");
    }
    let _ = std::fs::remove_dir_all(dir);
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
    assert_eq!(mesh.part_material("grip"), Some("polymer_black"), "the import keeps its material");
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

/// The rifle's slots: every option of every slot is an attachment document
/// that loads, and the rifle has a socket for each slot. Skips a clone
/// without the Git LFS bytes.
#[test]
fn every_rifle_slot_option_is_an_attachment_with_a_socket() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let rifle_path = root.join("assets/meshes/m4_rifle.json");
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
            let materials = attachment.is_ok_and(|m| m.parts.keys().all(|p| m.part_material(p).is_some()));
            assert!(materials, "{}/{}: every part names a material", slot.name, option.name);
        }
    }
}
