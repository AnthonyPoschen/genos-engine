use super::prepare_model;
use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
use genos_math::{Mat4, Vec3};
use std::collections::BTreeSet;

fn block(material: usize, low: Vec3, high: Vec3) -> Primitive {
    let mut source = Primitive {
        material: Some(material),
        ..Primitive::default()
    };
    let hull = genos_fracture::box_cell(low, high);
    for p in hull.vertices {
        source.positions.push([p.x, p.y, p.z]);
        source.texcoords.push([p.x, p.y]);
    }
    for face in hull.faces {
        for i in [0, 1, 2, 0, 2, 3] {
            source.indices.push(u32::from(face[i]));
        }
    }
    source
}

fn signed_volume(part: &Primitive) -> Result<f32, String> {
    let point = |[x, y, z]: [f32; 3]| Vec3::new(x, y, z);
    let origin = point(part.positions[0]);
    let mut edges = BTreeSet::new();
    let mut volume = 0.;
    for tri in part.indices.as_chunks::<3>().0 {
        let mut corners = [Vec3::ZERO; 3];
        for (j, &index) in tri.iter().enumerate() {
            let i = usize::try_from(index).map_err(|e| e.to_string())?;
            corners[j] = point(part.positions[i]) - origin;
            let next = usize::try_from(tri[(j + 1) % 3]).map_err(|e| e.to_string())?;
            assert!(edges.insert((
                part.positions[i].map(f32::to_bits),
                part.positions[next].map(f32::to_bits)
            )));
        }
        let [a, b, c] = corners;
        let cross = (b - a).cross(c - a);
        let i = usize::try_from(tri[0]).map_err(|e| e.to_string())?;
        assert!(cross.normalize().dot(point(part.normals[i])) > 0.9);
        volume += a.dot(cross) / 6.;
    }
    assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
    assert!(volume > 0.);
    Ok(volume)
}

#[test]
fn rotated_corner_keeps_both_walls_and_attached_fittings_in_closed_chunks() -> Result<(), String> {
    let source = GltfMesh {
        primitives: vec![
            block(0, Vec3::ZERO, Vec3::new(3., 3., 0.32)),
            block(0, Vec3::new(0., 0., 0.32), Vec3::new(0.32, 3., 2.32)),
            block(1, Vec3::new(0., 0.08, -0.06), Vec3::new(3., 0.56, 0.38)),
            block(2, Vec3::new(1., 1., -0.10), Vec3::new(2., 2., 0.01)),
            block(3, Vec3::new(0., 2.6, -2.), Vec3::new(3., 2.7, 0.)),
        ],
        ..GltfMesh::default()
    };
    let transform = Mat4::from_translation(Vec3::new(-20_000., 150., -16_880.))
        * Mat4::from_axis_angle(Vec3::Y, 0.51);
    let instance = MeshInstance {
        mesh: 0,
        node_name: Some("damage.house.left.support.solid".to_owned()),
        transform: transform.cols,
        skin: None,
    };
    let mut scene = GltfScene {
        meshes: vec![source.clone()],
        instances: vec![instance.clone()],
        ..GltfScene::default()
    };
    let mut repeat = scene.clone();
    prepare_model(&mut scene)?;
    prepare_model(&mut repeat)?;
    prepare_model(&mut repeat)?;
    assert_eq!(scene, repeat);
    assert_eq!(scene.instances[0], instance);
    assert_eq!(scene.meshes[0], source);
    let mut volumes = [0.; 3];
    let mut names = BTreeSet::new();
    for node in &scene.instances[1..] {
        let name = node.node_name.as_deref().ok_or("missing chunk id")?;
        assert!(name.starts_with("damage.house.left~") && name.ends_with(".support.shard"));
        assert!(names.insert(name));
        let primitives = &scene.meshes[node.mesh].primitives;
        assert_eq!(primitives[0].material, Some(0));
        for part in primitives {
            assert_eq!(part.texcoords.len(), part.positions.len());
            let material = part.material.ok_or("lost material")?;
            volumes[material] += signed_volume(part)?;
        }
    }
    assert!(names.len() >= 15);
    for (actual, expected) in volumes
        .into_iter()
        .zip([5. * 3. * 0.32, 3. * 0.48 * 0.44, 0.11])
    {
        assert!(
            (actual / expected - 1.).abs() < 0.04,
            "{actual} vs {expected}"
        );
    }
    Ok(())
}
