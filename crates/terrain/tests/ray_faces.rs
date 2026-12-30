use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
use genos_math::{Mat4, Vec3};
use genos_terrain::collision::Obstacles;

#[test]
fn segment_preserves_both_faces_and_separates_instances_after_paging() -> Result<(), String> {
    let panel = |name: &str, z| MeshInstance {
        node_name: Some(format!("damage.house.{name}.timber.solid")),
        transform: Mat4::from_translation(Vec3::Z * z).cols,
        mesh: 0,
        skin: None,
    };
    let mut site = Obstacles::default();
    site.add_model(&GltfScene {
        materials: vec![PbrMaterial {
            name: Some("wood".into()),
            ..Default::default()
        }],
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [-1., -1., 0.],
                    [1., -1., 0.],
                    [1., 1., 0.],
                    [-1., 1., 0.],
                    [-1., -1., -0.25],
                    [1., -1., -0.25],
                    [1., 1., -0.25],
                    [-1., 1., -0.25],
                ],
                indices: vec![0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6],
                material: Some(0),
                ..Default::default()
            }],
            ..Default::default()
        }],
        instances: vec![panel("far", 1.), panel("near", 4.), panel("beyond", -1.)],
        ..Default::default()
    })?;
    site.build();
    let start = Vec3::Z * 5.;
    let end = Vec3::ZERO;
    let hits = site.ray_faces(start, end);
    assert_eq!(hits.len(), 8);
    assert_eq!(hits[0], (1., 4, Vec3::Z));
    assert_eq!(hits[1], (1., 5, Vec3::Z));
    assert_eq!(hits[2], (1.25, 6, -Vec3::Z));
    assert_eq!(hits[4], (4., 0, Vec3::Z));
    assert_eq!(site.solid_group(hits[2].1), Some(hits[0].1));
    assert_ne!(site.solid_group(hits[4].1), site.solid_group(hits[0].1));
    assert!(site.ray_faces(end, end).is_empty());
    site.stream_collision([50_000., 0., 0.], 10);
    assert_eq!(site.ray_faces(start, end), hits);
    assert!(site.destroy_piece(hits[0].1, usize::MAX));
    assert_eq!(site.ray_faces(start, end), hits[4..]);
    Ok(())
}
