use super::{Hull, Mat4, Obstacles, Strike, Vec3};
use genos_fracture::{box_cell, voronoi, Cell};
use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};

fn primitive(cell: &Cell) -> Primitive {
    let mut part = Primitive {
        positions: cell.vertices.iter().map(|p| [p.x, p.y, p.z]).collect(),
        ..Primitive::default()
    };
    for face in &cell.faces {
        for edge in face[1..].windows(2) {
            part.indices
                .extend([face[0], edge[0], edge[1]].map(u32::from));
        }
    }
    part
}

fn panel(cells: &[Cell]) -> Result<Obstacles, String> {
    let mut scene = GltfScene::default();
    for (mesh, cell) in cells.iter().enumerate() {
        scene.instances.push(MeshInstance {
            mesh,
            node_name: Some(format!("damage.house.side~{mesh}.wall.shard")),
            transform: Mat4::IDENTITY.cols,
            skin: None,
        });
        let mut fitting = cell.clone();
        for p in &mut fitting.vertices {
            p.z = -p.z * 0.1;
        }
        scene.meshes.push(GltfMesh {
            name: None,
            primitives: vec![primitive(cell), primitive(&fitting)],
        });
    }
    let mut walls = Obstacles::default();
    walls.add_model(&scene)?;
    walls.build();
    Ok(walls)
}

#[test]
fn diagonal_bond_counts_the_full_masonry_cut_once_and_excludes_fittings() -> Result<(), String> {
    let wall = box_cell(Vec3::ZERO, Vec3::new(2., 2., 0.25));
    let seeds = [Vec3::new(0.5, 1.5, 0.125), Vec3::new(1.5, 0.5, 0.125)];
    let cells = voronoi(&wall, &seeds).map_err(|e| format!("{e:?}"))?;
    let walls = panel(&cells)?;
    let expected = 2_f32.sqrt() * 2. * 0.25;
    for (id, cell) in walls.fracture.cells.iter().enumerate() {
        let &[(other, area)] = cell.edges.as_slice() else {
            return Err(format!("cell {id} has bonds {:?}", cell.edges));
        };
        assert_eq!(other, 1 - id);
        assert!((area - expected).abs() < 1e-5, "area {area} vs {expected}");
    }
    Ok(())
}

fn block(x: f32, y: f32) -> Cell {
    box_cell(Vec3::new(x, y, 0.), Vec3::new(x + 1., y + 1., 0.25))
}

fn contact(half: f32) -> Strike {
    let point = Vec3::new(0.5, 0.5, 0.);
    Strike {
        point,
        normal: -Vec3::Z,
        hull: Hull::new(Mat4::IDENTITY, point, Vec3::new(half, half, 0.5)),
        closing: 12.,
        load: None,
        energy_kj: 100.,
        resistance_kj: 20.,
        collapse_after: 1,
    }
}

#[test]
fn dust_removes_collision_without_spawning_a_body() -> Result<(), String> {
    let walls = panel(&[block(0., 0.), block(1., 0.)])?;
    let hit = walls.fracture_with_dust(0, contact(3.), 0.5).ok_or("no fracture")?;
    assert_eq!(hit.released, 2);
    assert!(walls.pulverized(0));
    assert!(walls.fragment_pose(0).is_none());
    assert!(walls.fragment_pose(1).is_some());
    assert_eq!(walls.rubble_stats().0, 1);
    walls.reset_damage();
    assert!(walls.dust_cells().is_empty());
    Ok(())
}

#[test]
fn stress_crosses_a_shared_face_and_stops_at_a_small_gap() -> Result<(), String> {
    let walls = panel(&[block(0., 0.), block(1., 0.), block(2.005, 0.)])?;
    let hit = walls.fracture(0, contact(3.)).ok_or("no fracture")?;
    assert_eq!(hit.released, 2);
    assert!(walls.fragment_pose(1).is_some());
    assert!(walls.fragment_pose(2).is_none());
    Ok(())
}

#[test]
fn edge_contact_cannot_hold_a_fragment_after_its_footing_breaks() -> Result<(), String> {
    let walls = panel(&[block(0., 0.), block(0., 1.), block(1., 2.)])?;
    let mut strike = contact(0.05);
    strike.energy_kj = 8.;
    let hit = walls
        .fracture_with_dust(0, strike, 2.)
        .ok_or("no fracture")?;
    assert!(walls.pulverized(0));
    let center = Vec3::new(0.5, 1.5, 0.125);
    for _ in 0..6 {
        walls.step_rubble(1. / 60., &|_| Some(0.), None);
    }
    let fallen = walls
        .fragment_pose(1)
        .ok_or("lost upper block")?
        .transform_point(center);
    assert!(
        fallen.y < center.y && (fallen.z - center.z).abs() < 0.001,
        "{fallen:?}"
    );
    assert_eq!(hit.released, 2);
    assert!(walls.fragment_pose(2).is_none());
    Ok(())
}

#[test]
fn local_wear_follows_cell_boundaries_and_releases_an_island() -> Result<(), String> {
    let cells = (0_u16..25)
        .map(|i| block(f32::from(i % 5), f32::from(i / 5)))
        .collect::<Vec<_>>();
    let walls = panel(&cells)?;
    let face = |i: usize| walls.fracture.cells[i].triangles.start;
    assert_eq!(walls.wear_cell(face(1), 0.5, contact(3.)), Some(0.5));
    assert_eq!(walls.cell_wear(face(1) + 1), 0.5);
    assert_eq!(walls.cell_wear(face(0)), 0.);
    walls.reset_damage();
    assert_eq!(walls.cell_wear(face(1)), 0.);
    for i in [7, 11, 13, 17] {
        assert!(walls.fragment_pose(12).is_none());
        assert_eq!(walls.wear_cell(face(i), 1., contact(3.)), Some(1.));
    }
    assert!(walls.fragment_pose(12).is_some());
    assert_eq!(walls.broken_faces().len(), 5);
    walls.reset_damage();
    assert!(walls.broken_faces().is_empty());
    Ok(())
}

#[test]
fn chips_follow_the_cut_radius_and_side_until_reset() -> Result<(), String> {
    let walls = panel(&[block(0., 0.), block(1., 0.)])?;
    let right = walls.fracture.cells[1].triangles.start;
    let at = |x| {
        let mut hit = contact(3.);
        hit.point.x = x;
        hit.hull.center = hit.point;
        hit
    };
    walls.wear_chip(0, 0.4, at(0.5));
    let nearest = |x| walls.nearest_fracture_chip(right, at(x)).map(|h| h.point.x);
    assert_eq!(nearest(1.25), Some(0.5));
    assert_eq!(nearest(1.35), None);
    walls.wear_chip(right, 0.4, at(1.4));
    assert_eq!(nearest(1.25), Some(1.4));
    let mut back = at(1.25);
    back.normal = Vec3::Z;
    back.point.z = 0.25;
    assert!(walls.nearest_fracture_chip(right, back).is_none());
    walls.reset_damage();
    assert_eq!(nearest(1.25), None);
    Ok(())
}
