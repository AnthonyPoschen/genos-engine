//! Surface sockets (`docs/systems/character-fit.md`): a socket anchored to a
//! vertex or a face follows the shaped and the skinned surface.

use std::collections::BTreeMap;

use genos_docstore::Editable;
use genos_json::{parse, Value};
use genos_meshkernel::layers::resolved_sockets;
use genos_meshkernel::surface_socket::posed_surface_sockets;
use genos_meshkernel::{primitives, Mesh};

fn run(mesh: &mut Mesh, command: &str) -> Result<Value, String> {
    mesh.run(&parse(command)?).map(|reply| reply.1)
}

fn ok(mesh: &mut Mesh, command: &str) -> Value {
    let reply = run(mesh, command);
    assert!(reply.is_ok(), "{command}: {reply:?}");
    reply.unwrap_or(Value::Null)
}

fn wear(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(s, o)| ((*s).to_owned(), (*o).to_owned())).collect()
}

fn socket(mesh: &Mesh, worn: &[(&str, &str)], name: &str) -> Option<[f64; 3]> {
    resolved_sockets(mesh, &wear(worn)).into_iter().find(|s| s.name == name).map(|s| s.position)
}

fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// A body cube and a vest cube around it, the vest in an optional slot whose
/// `tight` option drives a slot shape that pulls the vest's +z face in 2 cm.
/// The vertex returned is a corner of that face.
fn vest() -> (Mesh, u64) {
    let mut mesh = primitives::cuboid([0.3, 0.5, 0.2]).unwrap_or_default();
    let body: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let added = mesh.append(&primitives::cuboid([0.34, 0.5, 0.26]).unwrap_or_default());
    assert!(mesh.add_part("body", None, &body, &[]).is_ok());
    assert!(mesh.add_part("vest", None, &added.added_vertices, &[]).is_ok());
    let front: Vec<u64> = added.added_vertices.iter().copied().filter(|v| mesh.model.vertices[v][2] > 0.1).collect();
    let deltas: Vec<String> = front.iter().map(|v| format!("[{v},0,0,-0.02]")).collect();
    ok(&mut mesh, &format!(r#"{{"command":"add_corrective_shape","name":"vest_tight","driver":"slots","deltas":[{}]}}"#, deltas.join(",")));
    ok(&mut mesh, r#"{"command":"set_slot","name":"vest","order":3,"optional":true,"default":"loose","options":[{"name":"loose","parts":["vest"]},{"name":"tight","parts":["vest"],"shapes":{"vest_tight":1}}]}"#);
    (mesh, front[0])
}

#[test]
fn a_socket_on_a_vertex_moves_with_the_slot_shape_of_its_part() {
    let (mut mesh, corner) = vest();
    let reply = ok(&mut mesh, &format!(r#"{{"command":"set_socket","name":"mag_pouch_l","surface":{{"vertex":{corner}}}}}"#));
    assert!(reply.get("sockets").is_some());
    let loose = socket(&mesh, &[], "mag_pouch_l").unwrap_or_default();
    let tight = socket(&mesh, &[("vest", "tight")], "mag_pouch_l").unwrap_or_default();
    let rest = mesh.model.vertices[&corner];
    assert!(gap(loose, rest) < 1e-12, "on the vertex at rest: {loose:?} from {rest:?}");
    assert!((loose[2] - tight[2] - 0.02).abs() < 1e-9 && (loose[0] - tight[0]).abs() < 1e-9, "the shape pulls the socket in 2 cm with the vest: {loose:?} -> {tight:?}");
    let bad = run(&mut mesh, r#"{"command":"set_socket","name":"x","surface":{"vertex":99999}}"#);
    assert!(bad.is_err_and(|e| e.contains("no vertex 99999")));
    let bad = run(&mut mesh, r#"{"command":"set_socket","name":"x","surface":{"face":1,"bary":[0.5,0.5]}}"#);
    assert!(bad.is_err_and(|e| e.contains("4 corners")), "bary has one weight per corner");
}

#[test]
fn a_near_anchor_lands_on_the_nearest_face_of_the_part_and_saves_as_that_face() {
    let (mut mesh, _) = vest();
    ok(&mut mesh, r#"{"command":"set_socket","name":"shoulder_pocket_r","surface":{"near":[-0.1,0.1,0.5],"part":"vest","offset":[0,0,0.01]}}"#);
    let placed = socket(&mesh, &[], "shoulder_pocket_r").unwrap_or_default();
    assert!(gap(placed, [-0.1, 0.1, 0.14]) < 1e-9, "1 cm out from the vest's front face: {placed:?}");
    let tight = socket(&mesh, &[("vest", "tight")], "shoulder_pocket_r").unwrap_or_default();
    assert!(gap(tight, [-0.1, 0.1, 0.12]) < 1e-9, "the tight vest pulls it in with the face: {tight:?}");
    let json = mesh.save_text();
    assert!(json.contains("\"face\""), "a near anchor is saved as a face and its weights");
    let again = Mesh::load_text(&json).unwrap_or_default();
    for worn in [&[][..], &[("vest", "tight")][..]] {
        assert_eq!(socket(&again, worn, "shoulder_pocket_r"), socket(&mesh, worn, "shoulder_pocket_r"), "the JSON form, wearing {worn:?}");
    }
    let binary = genos_meshkernel::binary::decode_mesh(&genos_meshkernel::binary::encode_mesh(&mesh)).unwrap_or_default();
    assert_eq!(binary.links.sockets, mesh.links.sockets, "the .gmesh form keeps the anchor");
    // An older reader finds the socket where it is at rest: its position is saved.
    let doc = parse(&json).unwrap_or(Value::Null);
    let saved = doc.get("sockets").and_then(Value::as_array).and_then(|l| l.first()).and_then(|s| s.get("position")).and_then(Value::as_array).map(|p| p.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
    assert_eq!(saved.map(|p| p.len()), Some(3));
}

#[test]
fn an_options_surface_socket_overrides_the_body_socket_only_while_worn() {
    let (mut mesh, corner) = vest();
    ok(&mut mesh, r#"{"command":"set_socket","name":"shoulder_pocket_r","position":[-0.1,0.2,0.1]}"#);
    ok(&mut mesh, &format!(r#"{{"command":"set_option_effects","slot":"vest","option":"tight","sockets":[{{"name":"shoulder_pocket_r","surface":{{"vertex":{corner}}}}}]}}"#));
    let tight = socket(&mesh, &[("vest", "tight")], "shoulder_pocket_r").unwrap_or_default();
    let shaped = mesh.model.vertices[&corner];
    assert!(gap(tight, [shaped[0], shaped[1], shaped[2] - 0.02]) < 1e-9, "the tight vest's socket, on its shaped surface: {tight:?}");
    assert_eq!(socket(&mesh, &[("vest", "loose")], "shoulder_pocket_r"), Some([-0.1, 0.2, 0.1]), "the loose vest gives none: the body's");
    assert_eq!(socket(&mesh, &[("vest", "none")], "shoulder_pocket_r"), Some([-0.1, 0.2, 0.1]), "no vest: the body's");
    let again = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(socket(&again, &[("vest", "tight")], "shoulder_pocket_r"), Some(tight), "the option's anchor saves");
}

#[test]
fn a_surface_socket_follows_the_skinned_surface_in_a_pose() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test/meshes/test_mannequin.json")).unwrap_or_default();
    let Ok(mut mesh) = Mesh::load_text(&text) else {
        assert!(text.starts_with("version https://git-lfs"), "the test mannequin loads");
        return;
    };
    // The vertex the forearm skins most.
    let weight = |v: &u64| mesh.model.weights.get(v).and_then(|l| l.iter().find(|i| i.bone == "forearm_l")).map_or(0.0, |i| i.weight);
    let vertex = mesh.model.vertices.keys().copied().max_by(|a, b| weight(a).total_cmp(&weight(b))).unwrap_or(0);
    ok(&mut mesh, &format!(r#"{{"command":"set_socket","name":"watch","surface":{{"vertex":{vertex}}}}}"#));
    let rotations = BTreeMap::from([("upper_arm_l", [0.0, 0.0, 50.0]), ("forearm_l", [40.0, 0.0, 0.0])]);
    let posed = posed_surface_sockets(&mesh, &BTreeMap::new(), &rotations);
    let skinned = genos_meshcheck::skin::skin_pose(&mesh.model, &rotations).vertices[&vertex];
    let watch = posed.iter().find(|s| s.name == "watch").map(|s| s.position).unwrap_or_default();
    assert!(gap(watch, skinned) < 1e-9, "on the skinned vertex: {watch:?} vs {skinned:?}");
    assert!(gap(watch, mesh.model.vertices[&vertex]) > 0.05, "the pose moved it");
    let bone = resolved_sockets(&mesh, &BTreeMap::new()).into_iter().find(|s| s.name == "watch").and_then(|s| s.bone);
    let heaviest = mesh.model.weights[&vertex].iter().max_by(|a, b| a.weight.total_cmp(&b.weight)).map(|i| i.bone.clone());
    assert_eq!(bone, heaviest, "its bone is the one that skins the anchor most");
    let reply = ok(&mut mesh, r#"{"command":"sockets"}"#);
    assert!(reply.get("sockets").and_then(Value::as_array).is_some_and(|l| l.iter().any(|s| s.get("surface").is_some())));
}
