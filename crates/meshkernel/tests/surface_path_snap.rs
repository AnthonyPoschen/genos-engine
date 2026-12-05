use genos_meshkernel::primitives;

#[test]
fn a_waypoint_inside_the_surface_snaps_out_along_the_line_of_sight() {
    let mesh = primitives::uv_sphere(0.5, 32, 24).unwrap_or_default();
    // Waypoints well inside the sphere; snapped from the front they land on
    // the front surface, so every path vertex is on the near side.
    let points = [[-0.2, 0.0, 0.0], [0.2, 0.0, 0.0]];
    let path = mesh.path_through_snapped(&points, false, None, Some([0.0, 0.0, 1.0]));
    let Ok(path) = path else {
        return assert!(path.is_ok(), "{path:?}");
    };
    assert!(
        path.iter()
            .all(|v| mesh.model.vertices.get(v).is_some_and(|p| p[2] > 0.3)),
        "on the front"
    );
}

#[test]
fn a_corridor_too_narrow_widens_until_a_path_fits() {
    let mesh = primitives::uv_sphere(0.5, 16, 12).unwrap_or_default();
    let points = [[-0.35, 0.1, 0.35], [0.35, -0.1, 0.35]];
    let narrow = mesh.path_through_snapped(&points, false, Some(0.01), None);
    assert!(narrow.is_ok(), "the corridor widens: {narrow:?}");
    let hopeless = mesh.path_through_snapped(&points, false, Some(1e-4), None);
    assert!(
        hopeless
            .as_ref()
            .is_err_and(|e| e.contains("widened up to")),
        "names the widest tried: {hopeless:?}"
    );
}
