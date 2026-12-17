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
    let hit = walls.fracture(0, strike).ok_or("no fracture")?;
    assert_eq!(hit.released, 2);
    assert!(walls.fragment_pose(1).is_some());
    assert!(walls.fragment_pose(2).is_none());
    Ok(())
}
