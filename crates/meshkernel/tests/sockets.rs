//! Sockets (animation plan stage 5): a named frame on a bone, or in the
//! document's own frame on a mesh with no rig, such as a weapon.

use genos_docstore::Editable;
use genos_json::{parse, Value};
use genos_meshkernel::{primitives, Mesh};

fn run(mesh: &mut Mesh, command: &str) -> Result<Value, String> {
    mesh.run(&parse(command)?).map(|reply| reply.1)
}

#[test]
fn a_weapon_with_no_rig_keeps_its_grip_frame_through_a_save() {
    let mut weapon = primitives::cuboid([0.03, 0.1, 0.2]).unwrap_or_default();
    let set = run(&mut weapon, r#"{"command":"set_socket","name":"grip_r","position":[0,-0.05,-0.035],"rotation":[22,16,0]}"#);
    assert!(set.is_ok(), "a socket needs no bone: {set:?}");
    assert!(run(&mut weapon, r#"{"command":"set_socket","name":"foregrip_l","position":[0.1,0,0.2]}"#).is_ok());
    let again = Mesh::load_text(&weapon.save_text()).unwrap_or_default();
    let grip = again.links.sockets.iter().find(|s| s.name == "grip_r").cloned();
    assert_eq!(grip.as_ref().map(|s| (s.bone.clone(), s.position, s.rotation)), Some((None, [0.0, -0.05, -0.035], [22.0, 16.0, 0.0])), "the frame saves and loads");
    let fore = again.links.sockets.iter().find(|s| s.name == "foregrip_l").map(|s| s.rotation);
    assert_eq!(fore, Some([0.0; 3]), "no rotation is none");
    let bad = run(&mut weapon, r#"{"command":"set_socket","name":"sight","bone":"barrel","position":[0,0.03,0]}"#);
    assert!(bad.is_err_and(|e| e.contains("no bone named barrel")), "a named bone must exist");
    let short = run(&mut weapon, r#"{"command":"set_socket","name":"muzzle","position":[0,0.03]}"#);
    assert!(short.is_err_and(|e| e.contains("position is [x, y, z]")));
}
