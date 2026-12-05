//! Edits in the selection's own frame: scale along any axes, taper, mirror
//! across a plane, flip and weight the selection, and transfer weights.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};

fn open(docs: &mut Documents, size: [f64; 3]) {
    let spec = format!(r#"{{"primitive":{{"kind":"cuboid","size":[{},{},{}]}}}}"#, size[0], size[1], size[2]);
    let mesh = starting_mesh(&parse(&spec).unwrap_or(Value::Null)).unwrap_or_default();
    docs.open("box", mesh).ok();
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("box", "agent", &parse(command).unwrap_or(Value::Null), None)
}

fn spread(docs: &Documents, dir: [f64; 3]) -> f64 {
    let along: Vec<f64> = docs
        .value("box")
        .map_or_else(|_| Vec::new(), |m| m.model.vertices.values().map(|p| p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2]).collect());
    along.iter().copied().fold(f64::NEG_INFINITY, f64::max) - along.iter().copied().fold(f64::INFINITY, f64::min)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn scale_along_a_diagonal_axis_leaves_the_crossing_diagonal_alone() {
    let mut docs = Documents::new();
    open(&mut docs, [2.0, 2.0, 2.0]);
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let (diagonal, across) = ([h, h, 0.0], [h, -h, 0.0]);
    let (d0, a0) = (spread(&docs, diagonal), spread(&docs, across));
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    let done = run(&mut docs, r#"{"command":"select_scale","axes":[[1,1,0]],"factor":[0.5,1,1]}"#);
    assert!(done.is_ok(), "{done:?}");
    assert!(near(spread(&docs, diagonal), d0 * 0.5), "halved along the axis");
    assert!(near(spread(&docs, across), a0), "unchanged across it");
    assert!(run(&mut docs, r#"{"command":"select_scale","axes":[[1,0,0],[2,0,0]],"factor":2}"#).is_err(), "parallel axes are refused");
}

#[test]
fn a_taper_narrows_toward_one_end_only() {
    let mut docs = Documents::new();
    open(&mut docs, [1.0, 4.0, 1.0]);
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    assert!(run(&mut docs, r#"{"command":"select_taper","axis":[0,1,0],"from":1,"to":0.5}"#).is_ok());
    let mesh = docs.value("box").cloned().unwrap_or_default();
    for p in mesh.model.vertices.values() {
        let want = if p[1] > 0.0 { 0.25 } else { 0.5 };
        assert!(near(p[0].abs(), want) && near(p[2].abs(), want), "{p:?}");
    }
    assert!(run(&mut docs, r#"{"command":"select_taper","axis":[0,0,0],"from":1,"to":0.5}"#).is_err());
}

#[test]
fn a_mirrored_copy_lands_across_the_plane_and_still_faces_out() {
    let mut docs = Documents::new();
    open(&mut docs, [1.0, 1.0, 1.0]);
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    run(&mut docs, r#"{"command":"select_move","delta":[2,0,0]}"#).ok();
    let done = run(&mut docs, r#"{"command":"select_mirror","axis":"x"}"#);
    assert!(done.is_ok(), "{done:?}");
    let mesh = docs.value("box").cloned().unwrap_or_default();
    assert_eq!(mesh.model.faces.len(), 12, "the original and its copy");
    assert_eq!(mesh.model.vertices.values().filter(|p| p[0] < 0.0).count(), 8, "the copy is across x = 0");
    let described = run(&mut docs, r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    let failures = described.get("failures").and_then(Value::as_array).map_or(usize::MAX, <[Value]>::len);
    assert_eq!(failures, 0, "both pieces are closed and wound outward: {described:?}");
    assert!(run(&mut docs, r#"{"command":"select_mirror","axis":"x","normal":[1,0,0]}"#).is_err(), "one plane only");
}

#[test]
fn flip_and_weight_act_on_the_selection_when_no_ids_are_given() {
    let mut docs = Documents::new();
    open(&mut docs, [1.0, 1.0, 1.0]);
    run(&mut docs, r#"{"command":"add_bone","name":"root","position":[0,-1,0],"tail":[0,1,0]}"#).ok();
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    let flipped = run(&mut docs, r#"{"command":"flip_faces"}"#).unwrap_or(Value::Null);
    assert_eq!(flipped.get("flipped").and_then(Value::as_u64), Some(6));
    let weighted = run(&mut docs, r#"{"command":"set_weights","weights":[{"bone":"root","weight":1}]}"#).unwrap_or(Value::Null);
    assert_eq!(weighted.get("vertices").and_then(Value::as_u64), Some(8));
    run(&mut docs, r#"{"command":"select","by":"none"}"#).ok();
    assert!(run(&mut docs, r#"{"command":"flip_faces"}"#).is_err(), "nothing to flip");
}

#[test]
fn cloth_takes_the_skin_of_the_body_under_it() {
    let mut docs = Documents::new();
    open(&mut docs, [1.0, 2.0, 1.0]);
    let body: Vec<u64> = docs.value("box").map_or_else(|_| Vec::new(), |m| m.model.vertices.keys().copied().collect());
    run(&mut docs, &format!(r#"{{"command":"add_part","name":"body","vertices":{body:?}}}"#)).ok();
    run(&mut docs, r#"{"command":"add_bone","name":"hip","position":[0,-1,0],"tail":[0,0,0]}"#).ok();
    run(&mut docs, r#"{"command":"add_bone","name":"chest","parent":"hip","position":[0,0,0],"tail":[0,1,0]}"#).ok();
    let mesh = docs.value("box").cloned().unwrap_or_default();
    let (low, high): (Vec<u64>, Vec<u64>) = body.iter().partition(|v| mesh.model.vertices[*v][1] < 0.0);
    run(&mut docs, &format!(r#"{{"command":"set_weights","vertices":{low:?},"weights":[{{"bone":"hip","weight":1}}]}}"#)).ok();
    run(&mut docs, &format!(r#"{{"command":"set_weights","vertices":{high:?},"weights":[{{"bone":"chest","weight":1}}]}}"#)).ok();
    run(&mut docs, r#"{"command":"select","by":"part","name":"body"}"#).ok();
    run(&mut docs, r#"{"command":"select_duplicate"}"#).ok();
    run(&mut docs, r#"{"command":"select_separate","name":"shirt"}"#).ok();
    run(&mut docs, r#"{"command":"select_scale","factor":1.1}"#).ok();
    let moved = run(&mut docs, r#"{"command":"transfer_weights","from":"body","to":"shirt"}"#);
    assert_eq!(moved.as_ref().ok().and_then(|v| v.get("weighted")).and_then(Value::as_u64), Some(8), "{moved:?}");
    let mesh = docs.value("box").cloned().unwrap_or_default();
    let shirt = mesh.part_vertices("shirt", false).unwrap_or_default();
    for v in shirt {
        let top = mesh.model.vertices[&v][1] > 0.0;
        let bone = mesh.model.weights.get(&v).and_then(|w| w.first()).map_or_else(String::new, |i| i.bone.clone());
        assert_eq!(bone, if top { "chest" } else { "hip" }, "vertex {v} at {:?}: {:?}", mesh.model.vertices[&v], mesh.model.weights.get(&v));
    }
    assert!(run(&mut docs, r#"{"command":"transfer_weights","from":"body","to":"body"}"#).is_err());
}
