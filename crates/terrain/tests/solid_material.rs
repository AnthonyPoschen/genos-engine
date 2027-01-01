//! Trace attribution must follow the triangle through BVH reordering.
use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
use genos_math::{Mat4, Vec3};
use genos_terrain::collision::Obstacles;

#[test]
fn trace_reports_the_hit_primitive_across_models_and_unnamed_gaps() -> Result<(), String> {
    let mut site = Obstacles::default();
    for (z, label) in [(0., "panel"), (5., "slate")] {
        let primitives = (0_u16..24)
            .rev()
            .map(|i| {
                let x = f32::from(i);
                Primitive {
                    positions: vec![[x, 0., 0.], [x + 1., 0., 0.], [x, 0., 1.]],
                    indices: vec![0, 1, 2],
                    material: (i % 2 == 0).then_some(0),
                    ..Default::default()
                }
            })
            .collect();
        site.add_model(&GltfScene {
            materials: vec![PbrMaterial {
                name: Some(label.into()),
                ..Default::default()
            }],
            meshes: vec![GltfMesh {
                primitives,
                ..Default::default()
            }],
            instances: vec![MeshInstance {
                node_name: Some("cover.solid".into()),
                transform: Mat4::from_translation(Vec3::Z * z).cols,
                mesh: 0,
                skin: None,
            }],
            ..Default::default()
        })?;
    }
    site.build();
    for (z, label) in [(0., "panel"), (5., "slate")] {
        for i in 0_u16..24 {
            let p = Vec3::new(f32::from(i) + 0.2, 0., z + 0.2);
            let id = site
                .trace(p + Vec3::Y, p - Vec3::Y, |_| None)
                .stopped_by
                .unwrap();
            assert_eq!(site.solid_material(id), (i % 2 == 0).then_some(label));
        }
    }
    assert_eq!(site.solid_material(usize::MAX), None);
    Ok(())
}
