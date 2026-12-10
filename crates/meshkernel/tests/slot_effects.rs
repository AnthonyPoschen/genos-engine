//! Slot hides and slot shapes: what an equipped option does to the wearer
//! (`docs/systems/slot-hides-and-shapes.md`).

use std::collections::BTreeMap;

use genos_docstore::Editable;
use genos_json::{parse, Value};
use genos_meshkernel::layers::{Slot, SlotOption};
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

/// A shirt cube of side 2 inside a vest cuboid `vest` in size, each in its own slot.
fn dressed(vest: [f64; 3]) -> Mesh {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let shirt: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let outer = primitives::cuboid(vest).unwrap_or_default();
    let added = mesh.append(&outer);
    assert!(mesh.add_part("shirt", None, &shirt, &[]).is_ok());
    assert!(mesh.add_part("vest", None, &added.added_vertices, &[]).is_ok());
    let slot = |name: &str, order: u32, part: &str| Slot { name: name.into(), order, optional: false, options: vec![SlotOption::part(part)], active: Some(part.into()), none: None };
    assert!(mesh.set_slot(slot("torso_inner", 1, "shirt")).is_ok());
    assert!(mesh.set_slot(slot("torso_outer", 3, "vest")).is_ok());
    mesh
}

fn run(mesh: &mut Mesh, command: &str) -> Result<Value, String> {
    mesh.run(&parse(command).unwrap_or(Value::Null)).map(|r| r.1)
}

fn failing(mesh: &Mesh) -> usize {
    mesh.layer_check(0.2).unwrap_or_default().iter().map(|p| p.vertices.len()).sum()
}

/// The shirt's eight corners pulled in to 0.9 of their place, recorded as `shirt_tight`.
fn with_tight_shape(mesh: &mut Mesh) -> Value {
    assert!(mesh.checkpoint("before_tight", "", None).is_ok());
    let shirt: Vec<u64> = mesh.part_vertices("shirt", false).unwrap_or_default().into_iter().collect();
    for id in shirt {
        if let Some(p) = mesh.model.vertices.get_mut(&id) {
            *p = p.map(|c| c * 0.9);
        }
    }
    run(mesh, r#"{"command":"record_slot_shape","name":"shirt_tight","base":"before_tight"}"#).unwrap_or(Value::Null)
}

#[test]
fn a_hidden_region_cannot_fail_the_layer_check() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    assert_eq!(failing(&mesh), 8, "the shirt's corners come through the small vest");
    let reply = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","hides":["shirt"]}"#);
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(failing(&mesh), 0, "the vest hides the shirt, so the shirt is not judged");
    let worn = run(&mut mesh, r#"{"command":"worn"}"#).unwrap_or(Value::Null);
    assert_eq!(worn.get("hidden_faces").and_then(Value::as_u64), Some(6), "{worn:?}");
    let check = run(&mut mesh, r#"{"command":"layer_check","poses":"rest","reach":0.2}"#).unwrap_or(Value::Null);
    assert_eq!(check.get("ok").and_then(Value::as_bool), Some(true), "{check:?}");
    assert_eq!(check.get("worn").and_then(|w| w.get("hidden_faces")).and_then(Value::as_u64), Some(6), "{check:?}");
}

#[test]
fn an_unequipped_option_hides_nothing() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    let mut slot = mesh.slots.get("torso_outer").cloned().unwrap_or_else(|| Slot::of_parts("torso_outer", 3, &[], None));
    slot.optional = true;
    slot.options[0].hides = vec!["shirt".into()];
    assert!(mesh.set_slot(slot).is_ok());
    assert_eq!(mesh.hidden_faces(&BTreeMap::new()).len(), 6);
    let off = BTreeMap::from([("torso_outer".to_owned(), "none".to_owned())]);
    assert!(mesh.hidden_faces(&off).is_empty(), "no option equipped, so nothing is hidden");
}

#[test]
fn a_recorded_slot_shape_leaves_the_rest_pose_and_tucks_the_shirt_when_worn() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    let rest = mesh.model.vertices.clone();
    let recorded = with_tight_shape(&mut mesh);
    assert_eq!(recorded.get("vertices").and_then(Value::as_u64), Some(8), "{recorded:?}");
    assert!(recorded.get("max_offset").and_then(Value::as_f64).is_some_and(|d| (d - 0.1 * 3.0_f64.sqrt()).abs() < 1e-9), "{recorded:?}");
    assert_eq!(mesh.model.vertices, rest, "the rest pose goes back to the checkpoint");
    assert_eq!(failing(&mesh), 8, "no option drives the shape yet");
    let reply = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","shapes":{"shirt_tight":1}}"#);
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(failing(&mesh), 0, "the vest pulls the shirt in, and the check judges it pulled in");
    assert_eq!(mesh.model.vertices, rest, "a worn shape does not edit the rest pose");
    let half = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","shapes":{"shirt_tight":0.25}}"#);
    assert!(half.is_ok());
    assert_eq!(failing(&mesh), 8, "a quarter of the pull leaves the corners out (0.975 > 0.95)");
}

#[test]
fn unknown_regions_and_shapes_are_refused() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    let region = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","hides":["feet"]}"#);
    assert!(region.as_ref().is_err_and(|e| e.contains("feet") && e.contains("not a part")), "{region:?}");
    let shape = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","shapes":{"ear_tuck":1}}"#);
    assert!(shape.as_ref().is_err_and(|e| e.contains("ear_tuck") && e.contains("record_slot_shape")), "{shape:?}");
    let weight = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","shapes":{"ear_tuck":2}}"#);
    assert!(weight.is_err(), "a weight is 0 to 1");
    let nothing = run(&mut mesh, r#"{"command":"record_slot_shape","name":"x","base":"nope"}"#);
    assert!(nothing.is_err());
    assert!(mesh.checkpoint("same", "", None).is_ok());
    let unmoved = run(&mut mesh, r#"{"command":"record_slot_shape","name":"x","base":"same"}"#);
    assert!(unmoved.as_ref().is_err_and(|e| e.contains("nothing moved")), "{unmoved:?}");
}

#[test]
fn weights_of_one_shape_add_and_stop_at_one() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    with_tight_shape(&mut mesh);
    for slot in ["torso_inner", "torso_outer"] {
        let option = if slot == "torso_inner" { "shirt" } else { "vest" };
        let reply = run(&mut mesh, &format!(r#"{{"command":"set_option_effects","slot":"{slot}","option":"{option}","shapes":{{"shirt_tight":0.75}}}}"#));
        assert!(reply.is_ok(), "{reply:?}");
    }
    assert_eq!(mesh.shape_weights(&BTreeMap::new()).get("shirt_tight").copied(), Some(1.0));
}

#[test]
fn hides_shapes_and_slot_shapes_survive_json_and_gmesh() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    with_tight_shape(&mut mesh);
    let reply = run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","hides":["shirt"],"shapes":{"shirt_tight":0.5}}"#);
    assert!(reply.is_ok(), "{reply:?}");
    let from_json = Mesh::load_text(&mesh.save_text());
    let from_gmesh = Mesh::load_binary(&mesh.save_binary());
    for back in [from_json, from_gmesh] {
        let back = back.unwrap_or_default();
        let option = back.slots.get("torso_outer").and_then(|s| s.option("vest")).cloned();
        assert_eq!(option.as_ref().map(|o| o.hides.clone()), Some(vec!["shirt".to_owned()]));
        assert_eq!(option.as_ref().and_then(|o| o.shapes.get("shirt_tight").copied()), Some(0.5));
        assert_eq!(back.slot_shape_names(), vec!["shirt_tight".to_owned()]);
        assert_eq!(back.model.correctives, mesh.model.correctives);
    }
}

#[test]
fn an_option_without_hides_or_shapes_saves_as_before() {
    let option = SlotOption::part("vest");
    let text = genos_json::encode(&option.to_json());
    assert!(!text.contains("hides") && !text.contains("shapes"), "{text}");
    let old = parse(r#"{"name":"vest","parts":["vest"],"clip_sets":[]}"#).unwrap_or(Value::Null);
    assert_eq!(SlotOption::from_json(&old), Ok(option));
}

#[test]
fn a_clip_sample_skins_the_worn_rest_pose() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    assert!(mesh.add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0])).is_ok());
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.set_weights(&all, &[("root".into(), 1.0)]).is_ok());
    let clip = run(&mut mesh, r#"{"command":"set_clip","name":"hold","duration":1,"tracks":[{"bone":"root","keys":[{"time":0,"rotation":[0,0,0]}]}]}"#);
    assert!(clip.is_ok(), "{clip:?}");
    with_tight_shape(&mut mesh);
    assert!(run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","shapes":{"shirt_tight":1}}"#).is_ok());
    let posed = mesh.sample_clip("hold", 0.0, false).unwrap_or_default();
    let corner = *mesh.part_vertices("shirt", false).unwrap_or_default().iter().next().unwrap_or(&0);
    let rest = mesh.model.vertices[&corner];
    let got = posed.vertices[&corner];
    for k in 0..3 {
        assert!((got[k] - rest[k] * 0.9).abs() < 1e-9, "{got:?} is the tucked corner of {rest:?}");
    }
    let bare = BTreeMap::from([("torso_outer".to_owned(), "none".to_owned())]);
    assert!(mesh.sample_clip_worn("hold", 0.0, false, &bare).is_ok());
}

#[test]
fn draw_groups_put_each_region_in_one_run() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(run(&mut mesh, r#"{"command":"set_option_effects","slot":"torso_outer","option":"vest","hides":["shirt"]}"#).is_ok());
    let groups = mesh.draw_groups();
    assert_eq!(groups.faces.len(), mesh.model.faces.len());
    assert_eq!(groups.regions.get("shirt").map(Vec::len), Some(1), "{groups:?}");
    assert_eq!(groups.regions.get("vest").map(Vec::len), Some(1), "{groups:?}");
    let hidden = groups.hidden_ranges(&["shirt".to_owned()]);
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0][1] - hidden[0][0], 6, "the shirt's six faces");
    assert_eq!(mesh.draw_groups(), groups, "the same order every time");
}

#[test]
fn a_worn_render_draws_only_the_active_option() {
    // A slot with two options side by side: the left cube and the right cube.
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let left: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let mut right_piece = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    for p in right_piece.model.vertices.values_mut() {
        p[0] += 3.0;
    }
    let right = mesh.append(&right_piece).added_vertices;
    assert!(mesh.add_part("left", None, &left, &[]).is_ok());
    assert!(mesh.add_part("right", None, &right, &[]).is_ok());
    let slot = Slot { name: "top".into(), order: 1, optional: true, options: vec![SlotOption::part("left"), SlotOption::part("right")], active: Some("left".into()), none: None };
    assert!(mesh.set_slot(slot).is_ok());
    let png = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("worn_render.png");
    let render = |mesh: &mut Mesh| {
        let command = format!(r#"{{"command":"render_view","size":64,"center":[3,0,0],"extent":1.5,"png":"{}","worn":true}}"#, png.display());
        run(mesh, &command).ok().and_then(|r| r.get("covered").and_then(Value::as_u64)).unwrap_or(0)
    };
    assert_eq!(render(&mut mesh), 0, "the right cube is not worn, so the view on it is empty");
    assert!(mesh.set_active("top", "right").is_ok());
    assert!(render(&mut mesh) > 100, "worn, the right cube fills the view");
}
