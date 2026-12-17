//! Grounded movement must test surfaces, including when the entire move
//! starts and ends clear of a narrow rail.
use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
use genos_math::{Mat4, Vec3};
use genos_terrain::collision::{Hull, Obstacles};

fn rail(origin: Vec3) -> Result<Obstacles, String> {
    let mesh = GltfMesh {
        primitives: vec![Primitive {
            positions: vec![
                [-5., 0.6, 0.],
                [5., 0.6, 0.],
                [5., 0.72, 0.],
                [-5., 0.72, 0.],
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Primitive::default()
        }],
        ..GltfMesh::default()
    };
    let place = |name: &str, at| MeshInstance {
        node_name: Some(name.to_owned()),
        transform: Mat4::from_translation(at).cols,
        mesh: 0,
        skin: None,
    };
    let mut instances = vec![place("grass", origin + Vec3::Z * 3.)];
    for i in 0..20 {
        instances.push(place(
            "rail.solid",
            origin - Vec3::Z * f32::from(i * 10_u16),
        ));
    }
    let mut solids = Obstacles::default();
    solids.add_model(&GltfScene {
        meshes: vec![mesh],
        instances,
        ..GltfScene::default()
    })?;
    solids.build();
    Ok(solids)
}

#[test]
fn thin_rail_stops_a_fast_walk_from_either_side_but_leaves_a_gap() -> Result<(), String> {
    let origin = Vec3::new(-20_000., 125., 18_000.);
    let index = rail(origin)?;
    assert_eq!(index.triangles(), 40);
    for side in [-1., 1.] {
        let start = origin + Vec3::Z * side * 4.;
        let delta = Vec3::Z * -side * 8.;
        let ground = |_: Vec3| Some(origin.y);
        let (travel, blocked) = index.walk(start, delta, None, &ground);
        assert!(blocked);
        assert!((travel.z.abs() - 3.688).abs() < 0.005);
        let (back, blocked) = index.walk(start + travel, -travel, None, &ground);
        assert!(!blocked && (travel + back).length() < 0.002);
        let (travel, blocked) = index.walk(start + Vec3::X * 5.5, delta, None, &ground);
        assert!(!blocked && (travel - delta).length() < 0.002);
    }
    Ok(())
}

#[test]
fn slide_continues_along_the_fence_and_stops_at_a_corner() -> Result<(), String> {
    let index = rail(Vec3::ZERO)?;
    let start = Vec3::new(-2., 0., 1.);
    let travel = Vec3::new(5., 0., -4.);
    let ground = |_: Vec3| Some(0.);
    let (slide, blocked) = index.walk(start, travel, None, &ground);
    assert!(blocked && (slide.x - 5.).abs() < 0.01 && (slide.z + 0.688).abs() < 0.01);
    let parked = Hull::new(
        Mat4::IDENTITY,
        Vec3::new(2., 1., 1.),
        Vec3::new(1., 0.8, 2.),
    );
    let (slide, blocked) = index.walk(start, travel, Some(parked), &ground);
    assert!(blocked && (slide.x - 2.688).abs() < 0.01 && (slide.z + 0.688).abs() < 0.01);
    Ok(())
}

#[test]
fn an_overhead_beam_and_a_low_kerb_do_not_block_the_walker() -> Result<(), String> {
    for y in [1.6, -0.6] {
        let index = rail(Vec3::Y * y)?;
        assert!(index
            .sweep(Hull::walker(Vec3::Z), Hull::walker(-Vec3::Z))
            .is_none());
    }
    Ok(())
}

#[test]
fn a_turning_corner_can_reach_a_rail_without_the_center_crossing_it() -> Result<(), String> {
    let index = rail(Vec3::ZERO)?;
    let car = |yaw| {
        Hull::new(
            Mat4::from_translation(Vec3::Z * 2.35) * Mat4::from_axis_angle(Vec3::Y, yaw),
            Vec3::Y,
            Vec3::new(1., 0.8, 2.3),
        )
    };
    assert!(index.sweep(car(0.), car(0.01)).is_none());
    assert!(index.sweep(car(0.), car(0.11)).is_some());
    Ok(())
}
