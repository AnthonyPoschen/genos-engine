use super::LiveScene;
use genos_foliage::grass::Stroke;
use genos_render::DrawKind;
use genos_scene::Camera;
use std::fs;

fn blade_glb() -> Vec<u8> {
    let mut json = br#"{
        "asset":{"version":"2.0"},
        "buffers":[{"byteLength":72}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
                     {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1}}]}],
        "nodes":[{"mesh":0,"name":"trunk.solid"}]
    }"#
    .to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let size = u32::try_from(json.len()).unwrap();
    let mut glb = b"glTF".to_vec();
    for n in [2, size + 28 + 72, size] {
        glb.extend(n.to_le_bytes());
    }
    glb.extend(b"JSON");
    glb.extend(json);
    glb.extend(72_u32.to_le_bytes());
    glb.extend(b"BIN\0");
    for n in [
        -0.1_f32, 0., 0., 0.1, 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1.,
    ] {
        glb.extend(n.to_le_bytes());
    }
    glb
}

#[test]
fn mixed_grass_survives_save_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::temp_dir().join(format!("genos-grass-mix-{}", std::process::id()));
    let dir = base.join("scenes");
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    let source = dir.join("meadow.scene");
    let scene = "name meadow\nkind terrain\nterrain flat.terrain\ncheckpoint hill 32 2 32 yaw 0\ncheck hill mean 1\n";
    fs::write(&source, scene)?;
    let open = || LiveScene::open_catalog(&dir, "meadow", genos_scene_lib::load_dir(&dir)?);
    assert!(open()?.save_grass().is_err());
    fs::write(&source, format!("{scene}terrain-grass paint.json\n"))?;
    fs::write(dir.join("paint.json"), r#"{"strokes":[]}"#)?;
    let mut live = open()?;
    let blade = base.join("blade.glb");
    let id = "../blade.glb";
    let mix = vec![(id.to_string(), 3), ("grass:7".to_string(), 1)];
    let brush = Stroke {
        center: [32., 32.],
        radius: 5.,
        seed: 13,
        length: [0.25, 0.65],
        width: 0.025,
        density: 64,
    };
    let paint = |live: &LiveScene| live.terrain_grass().unwrap().to_json();
    let before = paint(&live);
    assert!(live.paint_grass_mix(brush, mix.clone()).is_err());
    assert_eq!(paint(&live), before);
    fs::write(&blade, blade_glb())?;
    live.paint_grass_mix(brush, mix.clone())?;
    let history = paint(&live);
    let invalid = genos_json::parse(&genos_json::encode(&history).replace(id, "missing.glb"))?;
    assert!(live.restore_grass(&invalid).is_err());
    assert_eq!(paint(&live), history);
    fs::remove_file(&blade)?;
    live.restore_grass(&history)?;
    live.paint_grass_mix(brush, mix.clone())?;
    live.restore_grass(&before)?;
    let args = history
        .get("strokes")
        .unwrap()
        .as_array()
        .unwrap()
        .first()
        .unwrap();
    live.host()
        .scene_command("foliage_paint", args, &mut Camera::opening(), 1.)
        .unwrap()?;
    assert_eq!(paint(&live), history);
    fs::write(&blade, blade_glb())?;
    live.save_grass()?;
    drop(live);
    let reopened = open()?;
    let grass = reopened.terrain_grass().unwrap();
    assert_eq!(grass.mix(0), mix);
    assert!(grass.clumps().any(|c| c.mesh.as_deref() == Some(id)));
    assert!(grass.clumps().any(|c| c.mesh.as_deref() == Some("grass:7")));
    assert!(
        reopened
            .world()
            .objects
            .iter()
            .filter(|o| !o.hidden && matches!(o.kind, DrawKind::Mesh { .. }))
            .count()
            >= 2
    );
    drop(reopened);
    fs::remove_dir_all(base)?;
    Ok(())
}

#[test]
fn painted_tree_participates_in_wind_vehicle_collision_and_replay(
) -> Result<(), Box<dyn std::error::Error>> {
    use genos_foliage::tree::SweepBox;
    use genos_math::{Mat4, Vec3};
    let dir = std::env::temp_dir().join(format!("genos-brush-tree-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    fs::write(dir.join("tree.glb"), blade_glb())?;
    fs::write(
        dir.join("grove.flora.json"),
        r#"{"meshes":["tree.glb"],"trees":["tree.glb"]}"#,
    )?;
    fs::write(dir.join("grove.scene"),"name grove\nkind terrain\nterrain flat.terrain\ncheckpoint hill 32 2 32 yaw 0\ncheck hill mean 1\nterrain-wind 8 0 0 0 11\nterrain-grass paint.json\n")?;
    fs::write(dir.join("paint.json"), r#"{"strokes":[]}"#)?;
    let open = || LiveScene::open_game(&dir, std::path::Path::new("grove.scene"), &dir);
    let mut live = open()?;
    let stamp = Stroke {
        center: [32., 32.],
        radius: 12.,
        seed: 33,
        length: [3., 3.],
        width: 0.02,
        density: 225,
    };
    live.paint_grass_mix(stamp, vec![("tree.glb".into(), 1)])?;
    let roots = |live: &LiveScene| {
        live.terrain_trees()
            .map(|t| t.segments()[0].start)
            .collect::<Vec<_>>()
    };
    let expected = roots(&live);
    assert!(expected.len() > 1);
    assert!(live.terrain_grass().unwrap().clumps().next().is_none());
    live.save_grass()?;
    let mut live = open()?;
    assert_eq!(roots(&live), expected);
    let root = expected[0];
    assert_eq!(live.plant_ground(root.x, root.z, 0.2), None);
    let eye = root + Vec3::Y * genos_scene::CAMERA_HEIGHT;
    let fraction = live.tree_walk_fraction(eye - Vec3::Z, eye + Vec3::Z);
    assert!(fraction > 0. && fraction < 0.5, "fraction {fraction}");
    assert_eq!(live.tree_walk_fraction(eye - Vec3::Z * 0.45, eye - Vec3::Z), 1.);
    let tip = live.terrain_tree(0).unwrap().segments()[3].end;
    live.advance(0.25);
    assert!(live.terrain_tree(0).unwrap().segments()[3].end.x > tip.x);
    let command = |live: &mut LiveScene, name| {
        live.host()
            .scene_command(name, &genos_json::object([]), &mut Camera::opening(), 1.)
            .unwrap()
    };
    command(&mut live, "foliage_snapshot")?;
    let hull = |z| {
        SweepBox::new(
            Mat4::from_translation(root + Vec3::new(0., 0.5, z)),
            Vec3::ZERO,
            Vec3::new(0.85, 0.2, 2.),
        )
    };
    live.with_terrain_physics(|_, trees| {
        let impact = trees[0].sweep(hull(-8.), hull(8.)).unwrap();
        assert!(trees[0].resolve(impact, Vec3::Z * 10., 3000.).broken);
    });
    live.advance(0.25);
    assert!(live.terrain_tree(0).unwrap().segments()[0].broken);
    assert!(live.terrain_tree(0).unwrap().segments()[3].detached);
    live.paint_grass(Stroke {
        density: 0,
        ..stamp
    })?;
    assert!(roots(&live).is_empty());
    command(&mut live, "foliage_restore")?;
    assert_eq!(roots(&live), expected);
    assert!(!live.terrain_tree(0).unwrap().segments()[0].broken);
    assert_eq!(
        live.hit_tree(0, root + Vec3::Y * 0.5, Vec3::X * 500.),
        Some(0)
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn painted_grove_switches_between_canopy_and_interactive_trees() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-distant-grove-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    fs::write(dir.join("tree.glb"), blade_glb())?;
    fs::write(dir.join("grove.flora.json"), r#"{"meshes":["tree.glb"],"trees":["tree.glb"]}"#)?;
    fs::write(dir.join("grove.scene"), "name grove\nkind terrain\nterrain flat.terrain\nterrain-spacing 20\n\
        checkpoint hill 512 2 512 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n")?;
    fs::write(dir.join("paint.json"), r#"{"strokes":[]}"#)?;
    let mut live = LiveScene::open_game(&dir, std::path::Path::new("grove.scene"), &dir)?;
    let blank = live.terrain_grass().unwrap().to_json();
    let visible = |scene: &LiveScene| scene.world().objects.iter()
        .filter(|o| !o.hidden && matches!(o.kind, DrawKind::Mesh { .. })).count();
    let empty = visible(&live);
    let stamp = Stroke {
        center: [3200., 512.], radius: 96., seed: 33,
        length: [8., 10.], width: 0.02, density: 225,
    };
    live.paint_grass_mix(stamp, vec![("tree.glb".into(), 1)])?;
    assert_eq!(live.terrain_trees().count(), 0);
    assert!(visible(&live) > empty);
    let far = visible(&live);
    live.prepare_terrain(genos_scene::Vec3::new(3200., 2., 512.))?;
    assert!(live.terrain_trees().count() > 1);
    assert_eq!(visible(&live), empty + 1, "only the species batch remains");
    live.prepare_terrain(genos_scene::Vec3::new(512., 2., 512.))?;
    assert_eq!(visible(&live), far);
    live.restore_grass(&blank)?;
    assert_eq!(visible(&live), empty);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn layer_edits_move_draws_and_solid_trunks_together() -> Result<(), Box<dyn std::error::Error>> {
    use genos_math::Vec3;
    let dir = std::env::temp_dir().join(format!("genos-plant-layer-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    fs::write(dir.join("meadow.scene"), "name meadow\nkind terrain\nterrain flat.terrain\ncheckpoint hill 32 2 32 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n")?;
    fs::write(dir.join("blade.glb"), blade_glb())?;
    let paint = r#"{
        "terrains":{"beds":{"ground":"dirt","grass_density":0,"plant_density":1,
        "mix":[{"mesh":"blade.glb","weight":1,"scale":[1,3]}]}},
        "templates":{"Bank":[{"terrain":"beds","weight":1,"clump":[3,8]}]},
        "strokes":[{"template":"Bank","polygon":[[28,28],[36,28],[36,36],[28,36]],
        "density":100,"length":[1,1],"width":0.01,"seed":124,
        "plants":[[32,2,32,0,0.2,0.5]]}]}"#;
    fs::write(dir.join("paint.json"), paint)?;
    let open = || LiveScene::open_catalog(&dir, "meadow", genos_scene_lib::load_dir(&dir)?);
    let hit = |scene: &LiveScene, z: f32| {
        scene.terrain_obstacles().unwrap().trace(
            Vec3::new(32., 3.5, z + 0.5),
            Vec3::new(32., 3.5, z - 0.5),
            |_| None,
        ).stopped_by.is_some()
    };
    let visible = |scene: &LiveScene, z: f32| {
        scene.world().objects.iter().filter(|obj| !obj.hidden
            && obj.bounds.center == [32., 3., z] && obj.bounds.half[1] == 1.).count()
    };
    let mut live = open()?;
    assert_eq!(visible(&live, 32.), 1);
    assert!(hit(&live, 32.));
    let moved = genos_json::parse(&paint.replace("[32,2,32,", "[32,2,34,"))?;
    let zone = &moved.get("strokes").unwrap().as_array().unwrap()[0];
    let committed = live.terrain_grass().unwrap().to_json();
    let obstacles = live.terrain_obstacles().unwrap().clone();
    live.preview_plants(Some((None, zone)))?;
    assert_eq!(visible(&live, 33.), 1, "combined batch spans both plants");
    assert!(live.preview_plants(Some((Some(1), zone))).is_err());
    assert_eq!(visible(&live, 32.), 1, "invalid preview clears the draft");
    live.preview_plants(Some((Some(0), zone)))?;
    assert_eq!(visible(&live, 32.), 0);
    assert_eq!(visible(&live, 34.), 1);
    assert!(hit(&live, 32.) && !hit(&live, 34.));
    assert_eq!(live.terrain_grass().unwrap().to_json(), committed);
    live.preview_plants(None)?;
    assert_eq!(visible(&live, 32.), 1);
    live.preview_plants(Some((Some(0), zone)))?;
    live.restore_grass(&committed)?;
    assert_eq!(visible(&live, 32.), 1);
    assert!(std::sync::Arc::ptr_eq(&obstacles, live.terrain_obstacles().unwrap()));
    live.preview_plants(Some((Some(0), zone)))?;
    live.restore_grass(&moved)?;
    assert_eq!(visible(&live, 32.), 0);
    assert_eq!(visible(&live, 34.), 1);
    assert!(!hit(&live, 32.) && hit(&live, 34.));
    let objects = live.world().objects.len();
    live.restore_grass(&genos_json::parse(r#"{"strokes":[]}"#)?)?;
    assert_eq!(visible(&live, 34.), 0);
    assert!(!hit(&live, 34.));
    live.restore_grass(&moved)?;
    assert_eq!(live.world().objects.len(), objects);
    live.save_grass()?;
    drop(live);
    let reopened = open()?;
    assert_eq!(visible(&reopened, 34.), 1);
    assert!(hit(&reopened, 34.) && !hit(&reopened, 32.));
    drop(reopened);
    fs::remove_dir_all(dir)?;
    Ok(())
}
