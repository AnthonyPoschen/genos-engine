//! Clothing slots, the layer-penetration check and the push-inside fix.

use genos_meshkernel::layers::Slot;
use genos_meshkernel::primitives;
use genos_meshkernel::Mesh;

/// A shirt cube of side 2 inside a vest cuboid `vest` in size.
fn dressed(vest: [f64; 3]) -> Mesh {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let shirt: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let outer = primitives::cuboid(vest).unwrap_or_default();
    let added = mesh.append(&outer);
    assert!(mesh.add_part("shirt", None, &shirt, &[]).is_ok());
    assert!(mesh
        .add_part("vest", None, &added.added_vertices, &[])
        .is_ok());
    let slot = |name: &str, order: u32, part: &str| Slot {
        name: name.into(),
        order,
        alternatives: vec![part.into()],
        active: Some(part.into()),
    };
    assert!(mesh.set_slot(slot("torso_inner", 1, "shirt")).is_ok());
    assert!(mesh.set_slot(slot("torso_outer", 3, "vest")).is_ok());
    mesh
}

#[test]
fn a_vest_that_covers_everything_hides_the_shirt_and_passes() {
    let mesh = dressed([2.2, 2.2, 2.2]);
    let found = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].vertices.len(), 0);
    assert_eq!(found[0].occluded_faces.len(), 6);
}

#[test]
fn a_band_covers_part_of_the_shirt_and_is_not_a_failure() {
    let mesh = dressed([2.2, 1.0, 2.2]);
    let found = mesh.layer_check(0.05).unwrap_or_default();
    assert!(
        found[0].vertices.is_empty(),
        "the shirt shows around the band"
    );
    assert_eq!(found[0].occluded_faces.len(), 0);
}

#[test]
fn a_shirt_poking_through_is_reported_then_pushed_inside() {
    let mut mesh = dressed([1.9, 1.9, 1.9]);
    let found = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(found[0].vertices.len(), 8);
    assert!((found[0].max_depth - 0.05 * 3.0_f64.sqrt()).abs() < 1e-9);
    assert_eq!(mesh.push_inside("shirt", "vest", 0.2, 0.01).unwrap_or(0), 8);
    let after = mesh.layer_check(0.2).unwrap_or_default();
    assert_eq!(after[0].vertices.len(), 0);
    let corner = mesh
        .model
        .vertices
        .values()
        .take(8)
        .map(|p| p[0].abs())
        .fold(0.0, f64::max);
    assert!(
        (corner - (0.95 - 0.01 / 3.0_f64.sqrt())).abs() < 1e-9,
        "a gap of 0.01 under the vest"
    );
}

#[test]
fn swapping_needs_a_known_alternative() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh.set_active("torso_outer", "shirt").is_err());
    assert!(mesh.set_active("torso_outer", "vest").is_ok());
    assert_eq!(
        mesh.active_layers(),
        vec![(1, "shirt".to_owned()), (3, "vest".to_owned())]
    );
}

#[test]
fn without_a_rig_only_rest_is_checked() {
    let mesh = dressed([1.9, 1.9, 1.9]);
    let reports = mesh.layer_check_posed(0.2).unwrap_or_default();
    assert_eq!(reports[0].poses, 0);
    assert_eq!(reports[0].rest.vertices.len(), 8);
}

#[test]
fn a_shirt_clear_at_rest_pokes_through_mid_animation() {
    let mut mesh = dressed([2.2, 2.2, 2.2]);
    assert!(mesh
        .add_bone("root", None, [0.0, -1.5, 0.0], Some([0.0, 0.0, 0.0]))
        .is_ok());
    assert!(mesh
        .add_bone(
            "chest",
            Some("root"),
            [0.0, 0.0, 0.0],
            Some([0.0, 1.0, 0.0])
        )
        .is_ok());
    let shirt = mesh.part_vertices("shirt", false).unwrap_or_default();
    let vest = mesh.part_vertices("vest", false).unwrap_or_default();
    let (top, bottom): (Vec<u64>, Vec<u64>) =
        shirt.iter().partition(|v| mesh.model.vertices[*v][1] > 0.0);
    assert!(mesh.set_weights(&top, &[("chest".into(), 1.0)]).is_ok());
    assert!(mesh.set_weights(&bottom, &[("root".into(), 1.0)]).is_ok());
    assert!(mesh
        .set_weights(
            &vest.into_iter().collect::<Vec<_>>(),
            &[("root".into(), 1.0)]
        )
        .is_ok());
    let reports = mesh.layer_check_posed(0.5).unwrap_or_default();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].rest.vertices.len(), 0, "clear at rest");
    assert_eq!(
        reports[0].poses, 6,
        "the one parented bone, both ways about each axis"
    );
    let worst = reports[0].worst_pose.clone().unwrap_or_default();
    assert!(
        !worst.1.vertices.is_empty(),
        "turning the chest 30 degrees pushes the shirt through the vest"
    );
    assert!(worst.1.max_depth > 0.0);
    assert_eq!(
        reports,
        mesh.layer_check_posed(0.5).unwrap_or_default(),
        "deterministic"
    );
}
