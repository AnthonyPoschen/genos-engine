use super::{Group, Key, Mat4, Path, Vec3, World};
use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
use genos_scene::{Floor, Scene};

fn hinges(fitted: bool, open: bool) -> Result<(Group, World), String> {
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 5.,
        half_z: 5.,
        color: [0.; 3],
    }));
    let mut model = GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[0., 0., 1.], [1., 0., 1.], [0., 0., 2.]],
                indices: vec![0, 1, 2],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        ..GltfScene::default()
    };
    for name in ["cover", "latch"] {
        if name == "latch" && !fitted {
            continue;
        }
        model.instances.push(MeshInstance {
            mesh: 0,
            node_name: Some(name.into()),
            transform: Mat4::from_translation(Vec3::Y).cols,
            skin: None,
        });
    }
    let spec = genos_json::parse(&format!(
        r#"{{
        "key":"key_y", "sequential":true, "while_driving":true, "start":{},
        "parts":[
            {{"node":"latch","optional":true,"degrees_x":[0,-60],"seconds":0.5}},
            {{"node":"cover","degrees_x":[0,-90],"seconds":1}}
        ]
    }}"#,
        u8::from(open)
    ))?;
    let group = Group::load_group(
        &spec,
        Path::new("."),
        &mut model,
        &mut world,
        &mut std::collections::HashMap::new(),
        &mut vec![],
    )?;
    Ok((group, world))
}

fn degrees(group: &Group) -> Result<Vec<f64>, String> {
    group
        .readout()
        .get("degrees_x")
        .and_then(genos_json::Value::as_array)
        .ok_or("missing X angles")?
        .iter()
        .map(|v| v.as_f64().ok_or_else(|| "missing angle".into()))
        .collect()
}

#[test]
fn hinges_clear_in_order_and_reverse_from_the_current_angle() -> Result<(), String> {
    let (mut group, mut world) = hinges(true, false)?;
    let toggle = |key| key == Key::key_y;
    group.advance(toggle, false, 0.25);
    assert_eq!(degrees(&group)?, [-30., 0.]);
    group.advance(|_| false, false, 0.75);
    assert_eq!(degrees(&group)?, [-60., -45.]);
    group.advance(toggle, false, 0.5);
    assert_eq!(degrees(&group)?, [-60., 0.]);
    group.advance(|_| false, false, 0.5);
    assert_eq!(degrees(&group)?, [0., 0.]);
    group.advance(toggle, false, 2.);
    assert!(group.place(Mat4::IDENTITY, &mut world));
    // Negative X rotation swings the cover upwards about its authored hinge.
    let center = world.objects.last().ok_or("missing cover")?.bounds.center;
    assert!((center[1] - 2.5).abs() < 1e-5 && center[2].abs() < 1e-5);
    Ok(())
}

#[test]
fn missing_optional_hinge_leaves_no_delay_when_reopening() -> Result<(), String> {
    let (mut group, _) = hinges(false, true)?;
    assert_eq!(degrees(&group)?, [-90.]);
    group.advance(|_| true, false, 1.);
    assert_eq!(degrees(&group)?, [0.]);
    group.advance(|_| true, false, 0.5);
    assert_eq!(degrees(&group)?, [-45.]);
    Ok(())
}
