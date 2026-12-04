//! Try an edit, score it, keep it or go back; the list logs the choices.

use genos_meshkernel::primitives;

#[test]
fn a_revert_brings_the_mesh_back_and_the_next_try_branches_from_it() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let start = mesh.model.clone();
    assert!(mesh.checkpoint("base", "the block", Some(0.5)).is_ok());
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.to_sphere(1.0).is_ok());
    assert!(mesh.checkpoint("round", "to_sphere 1.0", Some(0.4)).is_ok());
    assert!(mesh.revert_to("base").is_ok());
    assert_eq!(mesh.model, start);
    assert!(mesh.checkpoint("other", "a second try", Some(0.7)).is_ok());
    let log = mesh.checkpoint_log();
    let names: Vec<&str> = log.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["base", "round", "other"]);
    assert_eq!(log[2].parent.as_deref(), Some("base"));
    assert!(log[1].delta.is_some_and(|d| (d + 0.1).abs() < 1e-9));
    assert!(log[2].delta.is_some_and(|d| (d - 0.2).abs() < 1e-9));
    assert!(mesh.revert_to("missing").is_err());
    assert!(mesh.checkpoint("", "", None).is_err());
}
