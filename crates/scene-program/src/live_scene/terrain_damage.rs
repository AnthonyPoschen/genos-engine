use super::LiveScene;
use genos_render::{identity_pose, pack_frame, DrawKind, FrameMemory, PackedDraw};
use genos_scene::Ceiling;
use std::fs;

const MODEL: &str = r#"{
    "asset":{"version":"2.0"},
    "buffers":[{"uri":"panel.bin","byteLength":36}],
    "bufferViews":[{"buffer":0,"byteLength":36}],
    "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
    "materials":[{"name":"glass","alphaMode":"BLEND","doubleSided":true,
        "pbrMetallicRoughness":{"baseColorFactor":[0.4,0.6,0.7,0.12]}}],
    "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]},
              {"primitives":[{"attributes":{"POSITION":0}},{"attributes":{"POSITION":0}}]}],
    "nodes":[
        {"mesh":0,"name":"damage.hut.left+pane-a.glass.solid","translation":[1,1,0]},
        {"mesh":0,"name":"damage.hut.left+pane-b.glass.solid","translation":[1,2,0]},
        {"mesh":1,"name":"damage.hut.left.support.solid","translation":[1,0,0],"scale":[1,3,1]},
        {"mesh":1,"name":"damage.hut.right.support.solid","translation":[2,0,0],"scale":[1,3,1]},
        {"mesh":1,"name":"damage.hut.roof.shell.solid","translation":[3,3,0],"scale":[1,0.2,1]},
        {"mesh":1,"name":"damage.hut.left.debris","translation":[4,0,0],"scale":[1,0.3,1]},
        {"mesh":1,"name":"damage.hut.pile.rubble","translation":[5,0,0]},
        {"mesh":1,"name":"damage.shed.gate.wall.solid","translation":[100,0,0]},
        {"mesh":1,"name":"damage.hut.left.intact","translation":[6,0,0]},
        {"mesh":1,"name":"damage.hut.left.intact.trim","translation":[7,0,0]}
    ]
}"#;

fn packed(live: &LiveScene, cache: &mut FrameMemory, vertical: [f32; 2]) -> Vec<[f32; 2]> {
    let mut view = identity_pose();
    view[0] = 1. / 128.;
    view[5] = 2. / (vertical[1] - vertical[0]);
    view[13] = -1. - view[5] * vertical[0];
    let world = live.world();
    cache.set_limit(world.frame_budget_bytes);
    cache.begin_frame();
    let frame = pack_frame(world, &view, [0., 1., 0.], cache);
    cache.finish_frame();
    frame
        .draws
        .iter()
        .zip(frame.draw_object)
        .filter_map(|(draw, index)| {
            let PackedDraw::Shape { model, .. } = draw else {
                return None;
            };
            (matches!(world.objects[index].kind, DrawKind::Mesh { .. }) && model[12] > 0.)
                .then_some([model[12], model[13]])
        })
        .collect()
}

#[test]
fn cached_draws_follow_breaks_collapse_and_reset() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-collapse-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    let terrain = dir.join("flat.terrain");
    if terrain.exists() {
        fs::remove_file(&terrain)?;
    }
    genos_terrain::pack(&raw, &terrain, [0, 0], [1, 1], [0., 1.])?;
    let vertices = [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.];
    fs::write(
        dir.join("panel.bin"),
        vertices
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>(),
    )?;
    fs::write(dir.join("hut.gltf"), MODEL)?;
    fs::write(
        dir.join("flat.scene"),
        "name flat\nkind terrain\nterrain flat.terrain\nterrain-model hut.gltf\n\
         checkpoint top 1 5 3 yaw 0\ncheck top mean 1\n",
    )?;
    let mut live = LiveScene::open_catalog(&dir, "flat", genos_scene_lib::load_dir(&dir)?)?;
    let obstacles = live.terrain_obstacles().ok_or("missing scenery")?.clone();
    let hit = |id: &str| {
        (0..obstacles.triangles())
            .find(|&i| obstacles.piece(i).is_some_and(|p| p.piece == id))
            .ok_or_else(|| format!("missing {id}"))
    };
    let mut cache = FrameMemory::default();
    let all = [-2., 5.];
    let both_primitives =
        |nodes: &[[f32; 2]]| nodes.iter().flat_map(|&xy| [xy; 2]).collect::<Vec<_>>();
    let intact = both_primitives(&[
        [1., 0.], [2., 0.], [3., 3.], [100., 0.], [6., 0.], [7., 0.],
    ]);
    // Each cosmetic mesh contributes two visible draws and no solid triangles.
    assert_eq!(obstacles.triangles(), 10);
    assert_eq!(packed(&live, &mut cache, all), intact);
    let glass = |live: &LiveScene, cache: &mut FrameMemory| {
        let mut view = identity_pose();
        view[0] = 0.125;
        view[5] = 0.125;
        cache.begin_frame();
        let frame = pack_frame(live.world(), &view, [0., 1., 0.], cache);
        cache.finish_frame();
        frame.glass.len()
    };
    assert_eq!(glass(&live, &mut cache), 6);
    obstacles.destroy_piece(hit("left+pane-a")?, 2);
    live.sync_terrain_damage(0.);
    assert_eq!(glass(&live, &mut cache), 3);
    assert_eq!(packed(&live, &mut cache, all), intact);
    // Rebuilding the ceiling can change the first terrain draw index.
    let left_draws = |scene: &LiveScene| {
        scene.terrain_piece_draws("hut").into_iter()
            .filter_map(|(name, index)| (name == "left").then_some(index)).collect::<Vec<_>>()
    };
    let left = left_draws(&live);
    assert_eq!(left.len(), 6);
    assert!(left.iter().all(|&i| !live.world().objects[i].hidden));
    obstacles.destroy_piece(hit("left")?, 2);
    live.sync_terrain_damage(0.);
    assert_eq!(glass(&live, &mut cache), 0);
    assert_eq!(
        packed(&live, &mut cache, all),
        both_primitives(&[[2., 0.], [3., 3.], [4., 0.], [100., 0.]])
    );

    let mut edit = live.scene().clone();
    edit.ceiling = Some(Ceiling {
        height: 57.,
        color: [0.6; 3],
    });
    live.replace_scene(edit);
    let left = left_draws(&live);
    assert_eq!(left.len(), 6);
    assert!(left.iter().all(|&i| live.world().objects[i].hidden));
    obstacles.destroy_piece(hit("right")?, 2);
    live.sync_terrain_damage(0.4);
    let falling = packed(&live, &mut cache, [2., 2.5]);
    assert_eq!(falling.len(), 2);
    for [x, y] in falling {
        assert!((x - 3.).abs() < 0.001 && (2.2..2.3).contains(&y));
    }
    live.sync_terrain_damage(0.7);
    assert_eq!(
        packed(&live, &mut cache, all),
        both_primitives(&[[5., 0.], [100., 0.]])
    );
    obstacles.destroy_piece(hit("gate")?, 2);
    live.sync_terrain_damage(0.);
    assert_eq!(packed(&live, &mut cache, all), [[5., 0.], [5., 0.]]);
    obstacles.reset_damage();
    live.sync_terrain_damage(0.);
    assert_eq!(packed(&live, &mut cache, all), intact);
    assert_eq!(glass(&live, &mut cache), 6);
    fs::remove_dir_all(dir)?;
    Ok(())
}
