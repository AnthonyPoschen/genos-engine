use genos_json::parse;
use genos_meshcheck::topology::check;
use genos_meshkernel::{document::starting_mesh, primitives::tube};

#[test]
fn skid_keeps_its_straight_run_and_round_bends() -> Result<(), String> {
    let spec = parse(
        r#"{"primitive":{"kind":"tube","radius":0.04,"segments":12,
        "sections":[[0,0,0,2,0,0],[1.5,0,0,1,0,0],
        [1.65,0.02,0,0.9659258262890683,0.25881904510252074,0],
        [1.85,0.12,0,0.8191520442889918,0.573576436351046,0]],
        "cuts":[0,2,3]}}"#,
    )?;
    let mesh = starting_mesh(&spec)?;
    assert_eq!(check(&mesh.model).failures(), Vec::<String>::new());
    assert_eq!(mesh.model.faces.len(), 98);
    let cap = mesh
        .model
        .faces
        .values()
        .find(|face| {
            face.iter()
                .all(|id| mesh.model.vertices[id][0].abs() < 1e-10)
        })
        .ok_or("missing start cap")?;
    let [_, ay, az] = mesh.model.vertices[&cap[0]];
    let [_, by, bz] = mesh.model.vertices[&cap[1]];
    assert!(ay * bz - az * by < 0.0, "start cap must face -X");
    let vertices: Vec<_> = mesh.model.vertices.values().copied().collect();
    assert_eq!(vertices.len(), 108);
    let (rings, _) = vertices.as_chunks::<12>();
    for (ring, x, y, degrees) in [
        (0, 0., 0., 0_f64),
        (1, 1.5, 0., 0.),
        (4, 1.65, 0.02, 15.),
        (8, 1.85, 0.12, 35.),
    ] {
        let (s, c) = degrees.to_radians().sin_cos();
        for &[px, py, pz] in &rings[ring] {
            assert!(((px - x) * c + (py - y) * s).abs() < 1e-10);
            assert!(((px - x).hypot(py - y).hypot(pz) - 0.04).abs() < 1e-10);
        }
    }
    for pair in rings.windows(2) {
        for (a, b) in pair[0].iter().zip(&pair[1]) {
            assert!((a[2] - b[2]).abs() < 1e-10, "twist in a planar bend");
        }
    }
    let midpoint_y = rings[6].iter().map(|p| p[1]).sum::<f64>() / 12.;
    assert!(
        (0.060..0.063).contains(&midpoint_y),
        "expected curved midpoint, got {midpoint_y}"
    );
    Ok(())
}

#[test]
fn collapsed_and_over_budget_tubes_are_refused() -> Result<(), String> {
    let a = [0., 0., 0., 1., 0., 0.];
    let b = [1., 1., 0., 0., 1., 0.];
    for end in [
        a,
        [1., 0., 0., 0., 0., 0.],
        [1., 0., 0., -1., 0., 0.],
        [f64::INFINITY, 0., 0., 1., 0., 0.],
    ] {
        assert!(tube(&[a, end], &[0], 0.1, 8, 10).is_err());
    }
    for r in [0., -1., f64::NAN, 1.] {
        assert!(tube(&[a, b], &[0], r, 8, 10).is_err());
    }
    assert!(tube(&[a, b], &[], 0.1, 8, 10).is_err());
    for cuts in [1, u32::MAX] {
        assert!(tube(&[a, b], &[cuts], 0.1, 8, 17).is_err_and(|e| e.contains("max_faces")));
    }
    assert_eq!(tube(&[a, b], &[1], 0.1, 8, 18)?.model.faces.len(), 18);
    Ok(())
}
