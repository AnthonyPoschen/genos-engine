//! Fit shapes (`docs/systems/character-fit.md`): `fit_to_layer` fits a vest
//! to the layer under it in one worn configuration and records the move as
//! a slot shape that configuration drives.

use std::collections::BTreeMap;

use genos_docstore::Editable;
use genos_json::{parse, Value};
use genos_meshkernel::layers::resolved_sockets;
use genos_meshkernel::{primitives, Mesh};

fn run(mesh: &mut Mesh, command: &str) -> Result<Value, String> {
    mesh.run(&parse(command)?).map(|reply| reply.1)
}

fn ok(mesh: &mut Mesh, command: &str) -> Value {
    let reply = run(mesh, command);
    assert!(reply.is_ok(), "{command}: {reply:?}");
    reply.unwrap_or(Value::Null)
}

fn num(v: &Value, path: &[&str]) -> f64 {
    path.iter().try_fold(v, |at, k| at.get(k)).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn radius(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// A body sphere (r 0.15), a thick shell top over it (r 0.20) in the top
/// slot, and a vest 1 cm thick over the shell (inner r 0.205, outer 0.215)
/// with a rigid pouch box on its front, in the vest slot.
fn kit() -> Mesh {
    let mut mesh = Mesh::default();
    let add = |mesh: &mut Mesh, piece: Mesh| mesh.append(&piece).added_vertices;
    let body = add(&mut mesh, primitives::uv_sphere(0.15, 24, 16).unwrap_or_default());
    let shell = add(&mut mesh, primitives::uv_sphere(0.20, 24, 16).unwrap_or_default());
    let outer = add(&mut mesh, primitives::uv_sphere(0.215, 24, 16).unwrap_or_default());
    let inner_piece = primitives::uv_sphere(0.205, 24, 16).unwrap_or_default();
    let before = mesh.model.faces.len();
    let inner = add(&mut mesh, inner_piece);
    // The vest's inner surface faces the body.
    let inner_faces: Vec<u64> = mesh.model.faces.keys().copied().skip(before).collect();
    assert!(mesh.flip_faces(&inner_faces).is_ok());
    let mut pouch_piece = primitives::cuboid([0.06, 0.08, 0.03]).unwrap_or_default();
    for p in pouch_piece.model.vertices.values_mut() {
        p[2] += 0.215 + 0.015;
    }
    let pouch = add(&mut mesh, pouch_piece);
    let vest: Vec<u64> = outer.iter().chain(&inner).copied().collect();
    assert!(mesh.add_part("body", None, &body, &[]).is_ok());
    assert!(mesh.add_part("shell", None, &shell, &[]).is_ok());
    assert!(mesh.add_part("vest", None, &vest, &[]).is_ok());
    assert!(mesh.add_part("pouch", Some("vest"), &pouch, &[]).is_ok());
    ok(&mut mesh, r#"{"command":"set_slot","name":"body","order":0,"options":[{"name":"body","parts":["body"]}]}"#);
    ok(&mut mesh, r#"{"command":"set_slot","name":"top","order":1,"optional":true,"default":"shell","options":[{"name":"shell","parts":["shell"]}]}"#);
    ok(&mut mesh, r#"{"command":"set_slot","name":"vest","order":3,"optional":true,"default":"vest","options":[{"name":"vest","parts":["vest"]}]}"#);
    mesh
}

#[test]
fn a_vest_fitted_with_the_shell_off_comes_down_to_the_body_within_the_gap() {
    let mut mesh = kit();
    let front = *mesh.part_vertices("vest", false).unwrap_or_default().iter().max_by(|a, b| mesh.model.vertices[a][2].total_cmp(&mesh.model.vertices[b][2])).unwrap_or(&0);
    ok(&mut mesh, &format!(r#"{{"command":"set_socket","name":"mag_pouch_c","surface":{{"vertex":{front}}}}}"#));
    let before = ok(&mut mesh, r#"{"command":"contact_check","parts":["vest"],"except":["pouch"],"under":["shell","body"],"wear":{"top":"none"},"reach":0.1}"#);
    assert!(before.get("parts").and_then(Value::as_array).is_some_and(|l| num(&l[0], &["max_gap"]) > 0.05), "unfitted, the vest stands 5 cm off the bare body: {before:?}");

    let fit = ok(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["shell","body"],"option":{"slot":"top","option":"none"},"gap":0.003,"rigid":["pouch"]}"#);
    assert_eq!(fit.get("name").and_then(Value::as_str), Some("vest_fit_bare"), "{fit:?}");
    assert!(num(&fit, &["max_gap"]) <= 0.004 + 1e-9 && num(&fit, &["min_height"]) >= 0.003 - 1e-9, "{fit:?}");
    assert!(num(&fit, &["rigid", "pouch"]) > 0.0, "the pouch follows the vest under it: {fit:?}");

    // The top slot with nothing on drives the shape; the shell keeps the vest where it was.
    let bare: BTreeMap<String, String> = BTreeMap::from([("top".to_owned(), "none".to_owned())]);
    assert_eq!(mesh.shape_weights(&bare).get("vest_fit_bare"), Some(&1.0));
    assert_eq!(mesh.shape_weights(&BTreeMap::new()).get("vest_fit_bare"), None);
    let contact = ok(&mut mesh, r#"{"command":"contact_check","parts":["vest"],"except":["pouch"],"under":["shell","body"],"wear":{"top":"none"},"reach":0.1}"#);
    let c = &contact.get("parts").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec)[0];
    assert!(num(c, &["inside"]) == 0.0 && num(c, &["max_gap"]) <= 0.004 + 1e-9 && num(c, &["judged"]) > 100.0, "the contact gate: {c:?}");
    let shelled = ok(&mut mesh, r#"{"command":"contact_check","parts":["vest"],"except":["pouch"],"under":["shell","body"],"reach":0.1}"#);
    let s = &shelled.get("parts").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec)[0];
    assert!(num(s, &["inside"]) == 0.0 && (num(s, &["max_gap"]) - 0.005).abs() < 0.002, "with the shell on the vest is as built: {s:?}");

    // The vest keeps its thickness, the pouch moves whole, and the anchored socket follows.
    let worn = mesh.worn_rest(&mesh.shape_weights(&bare)).into_owned();
    let outer_r = mesh.part_vertices("vest", false).unwrap_or_default().iter().map(|v| radius(worn[v])).fold(0.0, f64::max);
    assert!((outer_r - (0.15 + 0.003 + 0.01)).abs() < 0.004, "outer surface 1 cm over the fitted inner one: {outer_r}");
    let pouch: Vec<u64> = mesh.part_vertices("pouch", false).unwrap_or_default().into_iter().collect();
    let spans = |at: &BTreeMap<u64, [f64; 3]>| pouch.iter().flat_map(|a| pouch.iter().map(move |b| (*a, *b))).map(|(a, b)| radius([at[&a][0] - at[&b][0], at[&a][1] - at[&b][1], at[&a][2] - at[&b][2]])).collect::<Vec<f64>>();
    let (was, now) = (spans(&mesh.model.vertices), spans(&worn));
    assert!(was.iter().zip(&now).all(|(a, b)| (a - b).abs() < 1e-9), "the pouch moves as a rigid body");
    let shift = pouch.iter().map(|v| mesh.model.vertices[v][2] - worn[v][2]).sum::<f64>() / f64::from(u32::try_from(pouch.len()).unwrap_or(1));
    assert!(shift > 0.03, "the pouch came in with the vest: {shift}");
    let socket = |w: &BTreeMap<String, String>| resolved_sockets(&mesh, w).into_iter().find(|s| s.name == "mag_pouch_c").map_or(0.0, |s| radius(s.position));
    assert!((socket(&BTreeMap::new()) - 0.215).abs() < 1e-6 && socket(&bare) < 0.17, "the socket on the vest follows the fit: {} -> {}", socket(&BTreeMap::new()), socket(&bare));

    // A second fit replaces the shape, and a bad option is refused.
    let again = ok(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["shell","body"],"option":{"slot":"top","option":"none"},"gap":0.003,"rigid":["pouch"]}"#);
    assert!((num(&again, &["max_offset"]) - num(&fit, &["max_offset"])).abs() < 1e-9, "the fit runs with its own shape off: {again:?}");
    let bad = run(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["body"],"option":{"slot":"top","option":"tshirt"}}"#);
    assert!(bad.is_err_and(|e| e.contains("tshirt is not an option")));
    let saved = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(saved.shape_weights(&bare).get("vest_fit_bare"), Some(&1.0), "the none effects save");
}

#[test]
fn cloth_that_the_vest_itself_hides_is_still_under_the_vest() {
    let mut mesh = kit();
    let front: Vec<u64> = mesh.part_vertices("shell", false).unwrap_or_default().into_iter().filter(|v| mesh.model.vertices[v][2] > 0.0).collect();
    assert!(mesh.add_part("shell_under_vest", Some("shell"), &front, &[]).is_ok());
    ok(&mut mesh, r#"{"command":"set_option_effects","slot":"vest","option":"vest","hides":["shell_under_vest"]}"#);
    let fit = ok(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["shell","body"],"option":{"slot":"top","option":"shell"},"gap":0.003,"rigid":["pouch"]}"#);
    assert!(num(&fit, &["max_offset"]) < 0.01, "the vest stays on the shell it hides, not on the body under it: {fit:?}");
    let contact = ok(&mut mesh, r#"{"command":"contact_check","parts":["vest"],"except":["pouch"],"under":["shell","body"],"reach":0.1}"#);
    let c = &contact.get("parts").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec)[0];
    assert!(num(c, &["inside"]) == 0.0 && num(c, &["max_gap"]) <= 0.0045, "the contact check measures the vest on the hidden shell: {c:?}");
}

#[test]
fn a_pouch_on_a_rigid_plate_panel_moves_with_the_panel() {
    let mut mesh = kit();
    // The vest's front cap is a rigid plate panel; the pouch sits on it, with no soft vest within reach.
    let panel: Vec<u64> = mesh.part_vertices("vest", false).unwrap_or_default().into_iter().filter(|v| mesh.model.vertices[v][2] > 0.12).collect();
    assert!(mesh.add_part("panel", Some("vest"), &panel, &[]).is_ok());
    let fit = ok(&mut mesh, r#"{"command":"fit_to_layer","parts":["vest"],"under":["shell","body"],"option":{"slot":"top","option":"none"},"gap":0.003,"attach":0.05,"rigid":["panel","pouch"]}"#);
    assert!(num(&fit, &["rigid", "panel"]) > 0.0 && num(&fit, &["rigid", "pouch"]) > 0.0, "the pouch follows the panel placed before it: {fit:?}");
    let bare: BTreeMap<String, String> = BTreeMap::from([("top".to_owned(), "none".to_owned())]);
    let worn = mesh.worn_rest(&mesh.shape_weights(&bare)).into_owned();
    let pouch: Vec<u64> = mesh.part_vertices("pouch", false).unwrap_or_default().into_iter().collect();
    let gaps = |at: &BTreeMap<u64, [f64; 3]>| pouch.iter().flat_map(|a| panel.iter().step_by(7).map(move |b| (*a, *b))).map(|(a, b)| radius([at[&a][0] - at[&b][0], at[&a][1] - at[&b][1], at[&a][2] - at[&b][2]])).collect::<Vec<f64>>();
    let (was, now) = (gaps(&mesh.model.vertices), gaps(&worn));
    let worst = was.iter().zip(&now).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(worst < 1e-6, "pouch and panel move as one body: {worst}");
    let shift = pouch.iter().map(|v| mesh.model.vertices[v][2] - worn[v][2]).sum::<f64>() / f64::from(u32::try_from(pouch.len()).unwrap_or(1));
    assert!(shift > 0.02, "the pouch came in with the panel: {shift}");
}

