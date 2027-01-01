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
fn a_walker_meets_the_nearest_parked_body_in_either_order() {
    let index = Obstacles::default();
    let car = |z| Hull::new(Mat4::IDENTITY, Vec3::new(0., 1., z), Vec3::new(1., 0.8, 2.));
    for parked in [[car(5.), car(10.)], [car(10.), car(5.)]] {
        let (travel, blocked) =
            index.walk_with_hulls(Vec3::ZERO, Vec3::Z * 12., &parked, &|_| Some(0.));
        assert!(blocked && (travel.z - 2.688).abs() < 0.01);
        assert!(!parked[0].overlaps(parked[1]));
        assert!(parked[0].overlaps(car(7.)));
    }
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

#[test]
fn a_hit_names_the_original_solid_triangle_after_spatial_sorting() -> Result<(), String> {
    let index = rail(Vec3::ZERO)?;
    let tip = |z| {
        Hull::new(
            Mat4::IDENTITY,
            Vec3::new(3., 0.62, z),
            Vec3::new(0.01, 0.01, 0.01),
        )
    };
    for (z, id) in [(0., 0), (-190., 38)] {
        let hit = index
            .sweep(tip(z + 1.), tip(z - 1.))
            .ok_or("missed the rail")?;
        assert_eq!(hit.triangle, Some(id));
    }
    Ok(())
}

#[test]
fn a_step_supports_feet_at_the_upper_edge_without_becoming_a_wall() -> Result<(), String> {
    let origin = Vec3::new(-20_000., 125., 18_000.);
    let step = |height, z| MeshInstance {
        node_name: Some("tread.ground".into()),
        transform: Mat4::from_translation(origin + Vec3::new(0., height, z)).cols,
        mesh: 0,
        skin: None,
    };
    let mut index = Obstacles::default();
    index.add_model(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [0., 0., 0.],
                    [1., 0., 0.],
                    [1., 0., 1.],
                    [0., 0., 1.],
                    [2., 0.25, 0.],
                ],
                indices: vec![0, 2, 1, 0, 3, 2, 1, 2, 4],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![step(0.375, 1.), step(0.125, 0.), step(0.75, 1.)],
        ..GltfScene::default()
    })?;
    index.build();
    let foot = |z| origin + Vec3::new(0.5, 0., z);
    assert_eq!(index.ground_height(foot(0.5)), Some(125.125));
    assert_eq!(index.ground_height(foot(1.)), Some(125.375));
    assert_eq!(index.ground_height(foot(1.5)), Some(125.375));
    assert_eq!(index.ground_height(foot(1.5) + Vec3::Y), None);
    assert_eq!(index.ground_height(foot(2.1)), None);
    let slope = origin + Vec3::new(1.25, 0., 0.5);
    assert_eq!(index.ground_height(slope), Some(125.1875));
    assert_eq!(index.ground_height(slope + Vec3::X * 0.5), None);
    assert!(index
        .sweep(Hull::walker(foot(-1.)), Hull::walker(foot(3.)))
        .is_none());
    Ok(())
}

#[test]
fn breaking_sections_opens_their_path_and_only_the_damaged_house_collapses() -> Result<(), String> {
    let mut index = rail(Vec3::ZERO)?;
    let panel = |name: &str, x| MeshInstance {
        node_name: Some(name.into()),
        transform: Mat4::from_translation(Vec3::new(x, 0., 5.)).cols,
        mesh: 0,
        skin: None,
    };
    index.add_model(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[-1., 0., 0.], [1., 0., 0.], [1., 2., 0.], [-1., 2., 0.]],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![
            panel("damage.house.gate.timber.solid", 0.),
            panel("damage.house.east.support.solid", 3.),
            panel("damage.house.west.support.solid", 6.),
            panel("damage.house.roof.shell.solid", 9.),
            panel("damage.shop.east.support.solid", 12.),
            panel("damage.house.east.support.solid", 15.),
            panel("damage.house.gate.debris", 0.),
            panel("damage.house.pile.rubble", 6.),
        ],
        ..GltfScene::default()
    })?;
    index.build();
    let scene = std::sync::Arc::new(index);
    let driver = scene.clone();
    let hit = |x| {
        let foot = |z| Hull::walker(Vec3::new(x, 0., z));
        driver
            .sweep(foot(7.), foot(3.))
            .and_then(|hit| hit.triangle)
    };
    let gate = hit(0.).ok_or("missing gate")?;
    let east = hit(3.).ok_or("missing support")?;
    let west = hit(6.).ok_or("missing support")?;
    let same_support = hit(15.).ok_or("missing second part of the support")?;
    assert_eq!(
        scene.piece(gate).ok_or("missing gate record")?.role,
        "timber"
    );
    assert!(!scene.destroy_piece(0, 2));
    let center = Vec3::new(0., 1., 5.);
    assert_eq!(scene.pieces_in_sphere(center, 1.9).len(), 1);
    assert_eq!(scene.pieces_in_sphere(center, 2.1).len(), 2);
    assert!(scene.destroy_piece(gate, 2));
    assert_eq!(scene.pieces_in_sphere(center, 1.9).len(), 0);
    let (_, blocked) = scene.walk(Vec3::new(0., 0., 7.), -Vec3::Z * 4., None, &|_| Some(0.));
    assert!(!blocked && hit(0.).is_none());
    assert!(scene.destroy_piece(east, 2));
    let revision = scene.damage_revision();
    assert!(!scene.destroy_piece(same_support, 2) && hit(15.).is_none());
    assert_eq!(scene.damage_revision(), revision);
    assert_eq!(scene.lost_supports("house"), 1);
    assert!(scene.is_destroyed("house", "east") && hit(3.).is_none());
    assert!(!scene.is_collapsed("house") && hit(9.).is_some());
    assert!(scene.destroy_piece(west, 2));
    assert!(scene.is_collapsed("house") && scene.is_destroyed("house", "roof"));
    assert!(scene.was_broken("house", "west") && !scene.was_broken("house", "roof"));
    assert!(hit(9.).is_none() && hit(12.).is_some());
    assert!(scene
        .sweep(Hull::walker(Vec3::Z), Hull::walker(-Vec3::Z))
        .is_some());
    let collapsed = scene.damage_revision();
    assert!(collapsed > revision);
    scene.reset_damage();
    assert!(scene.damage_revision() > collapsed && !scene.was_broken("house", "west"));
    assert!(!scene.is_collapsed("house") && scene.lost_supports("house") == 0);
    assert_eq!(hit(0.), Some(gate));
    assert_eq!(hit(3.), Some(east));
    assert!(hit(9.).is_some());
    Ok(())
}

#[test]
fn surface_effects_cross_each_piece_once_and_never_break_cover() -> Result<(), String> {
    use genos_terrain::collision::Passage;
    let plane = |piece: &str, z| MeshInstance {
        node_name: Some(format!("damage.house.{piece}.solid")),
        transform: Mat4::from_translation(Vec3::Z * z).cols,
        mesh: 0,
        skin: None,
    };
    let mut index = Obstacles::default();
    index.add_model(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[-3., 0., 0.], [3., 0., 0.], [3., 3., 0.], [-3., 3., 0.]],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![
            plane("gate.timber", 4.),
            plane("gate.timber", 3.8),
            plane("rear.wall", 2.),
            plane("corner.support", 0.),
        ],
        ..GltfScene::default()
    })?;
    index.build();
    let start = Vec3::new(-0.5, 1., 5.);
    let end = Vec3::new(0.5, 1., -1.);
    let passage = Passage {
        retain: 0.5,
        deflection: 0.2,
    };
    let light = |p: &genos_terrain::collision::Piece| (p.role == "timber").then_some(passage);
    let blocked = index.trace(start, end, light);
    assert_eq!(blocked.passed, 1);
    assert_eq!(blocked.remaining, 0.);
    let wall = blocked.stopped_by.ok_or("missed rear wall")?;
    assert_eq!(index.piece(wall).ok_or("wall")?.role, "wall");
    for _ in 0..1000 {
        let trace = index.trace(start, end, |_| Some(passage));
        assert!(trace.stopped_by.is_none());
        assert_eq!(trace.passed, 3);
        assert_eq!(trace.remaining, 0.125);
        assert!(trace.direction.x > (end - start).normalize().x);
        assert!((trace.direction.length() - 1.).abs() < 1e-5);
    }
    assert_eq!(index.damage_revision(), 0);
    assert_eq!(index.lost_supports("house"), 0);
    assert_eq!(index.trace(start, end, light).stopped_by, Some(wall));
    assert!(index.destroy_piece(wall, 2));
    let next = index
        .trace(start, end, light)
        .stopped_by
        .ok_or("missed support")?;
    assert_eq!(index.piece(next).ok_or("support")?.role, "support");
    let clear = index.trace(start + Vec3::X * 10., end + Vec3::X * 10., |_| None);
    assert!(clear.stopped_by.is_none() && clear.passed == 0);
    assert_eq!(index.trace(start, start, |_| None).end, start);
    Ok(())
}

#[test]
fn trace_requests_validate_the_selected_game_profile() -> Result<(), String> {
    let scene = rail(Vec3::ZERO)?;
    let query = |profile: &str| {
        let request = genos_json::parse(&format!(
            r#"{{"from":[0,0.65,1],"to":[0,0.65,-1],"profile":{profile}}}"#
        ))?;
        scene.trace_query(&request)
    };
    let report = query("{}")?;
    assert_eq!(
        report.get("stopped_by").and_then(genos_json::Value::as_str),
        Some("fixed")
    );
    assert!(query(r#"{"wall":{"retain":1.5,"deflection":0.2}}"#).is_err());
    assert!(query(r#"{"wall":{"retain":0.2,"deflection":-0.2}}"#).is_err());
    assert!(query("null").is_err());
    assert_eq!(scene.damage_revision(), 0);
    Ok(())
}

#[test]
fn a_walk_surface_only_replaces_the_nearby_floor_for_characters() -> Result<(), String> {
    let origin = Vec3::new(-80_000., 30., 74_000.);
    let panel = |near, far| GltfMesh {
        primitives: vec![Primitive {
            positions: vec![[0., near, 0.], [1., near, 0.], [1., far, 1.], [0., far, 1.]],
            indices: vec![0, 2, 1, 0, 3, 2],
            ..Primitive::default()
        }],
        ..GltfMesh::default()
    };
    let place = |mesh, name: &str, height| MeshInstance {
        node_name: Some(name.into()),
        transform: Mat4::from_translation(origin + Vec3::Y * height).cols,
        mesh,
        skin: None,
    };
    let mut site = Obstacles::default();
    site.add_model(&GltfScene {
        meshes: vec![panel(0.2, 0.2), panel(0., 0.2)],
        instances: vec![
            place(0, "step.deck", 0.),
            place(1, "step.walk", 0.),
            place(1, "upstairs.walk", 3.),
        ],
        ..GltfScene::default()
    })?;
    site.build();
    assert_eq!((site.walking_triangles(), site.deck_triangles(), site.triangles()), (4, 2, 0));
    for i in (0_u16..=16).chain((0..16).rev()) {
        let z = f32::from(i) / 16.;
        let at = origin + Vec3::new(0.5, 0., z);
        let tread = site.support_height(at, origin.y);
        assert_eq!(tread, 30.2);
        assert!((site.walking_height(at, tread) - (30. + 0.2 * z)).abs() < 1e-5);
        assert_eq!(site.walking_height(at, 29.), 29.);
        assert_eq!(site.walking_height(at + Vec3::X, tread), tread);
        assert!((site.walking_height(at, 33.2) - (33. + 0.2 * z)).abs() < 1e-5);
    }
    Ok(())
}
