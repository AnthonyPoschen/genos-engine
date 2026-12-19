use std::path::Path;

use genos_render::{DrawKind, World};
use genos_scene_program::native_mesh::{NativeScene, Transform};

const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";
const BOOT_SOLE_Y: f32 = -0.045;
const KIT_FRONT_Z: f32 = 0.27;

pub fn add(world: World) -> Result<World, String> {
    let mut scene = NativeScene::new(world);
    let path = Path::new(SOLDIER);
    scene
        .preload(path)
        .map_err(|error| format!("{SOLDIER}: {error}"))?;
    let standing = Transform {
        translation: [0.0, -BOOT_SOLE_Y, 0.0],
        ..Transform::IDENTITY
    };
    let soldier = scene.spawn(path, standing)?;
    let world = scene.into_world();

    // The native loader can omit a missing attachment. Only the M4 extends
    // beyond the front of the kit in this fixed rest pose.
    let rifle = world.objects[soldier.objects]
        .iter()
        .any(|object| match &object.kind {
            DrawKind::Mesh {
                vertices,
                texcoords,
                ..
            } => !texcoords.is_empty() && vertices.iter().any(|point| point[2] > KIT_FRONT_Z),
            DrawKind::SkinnedMesh {
                vertices,
                texcoords,
                ..
            } => !texcoords.is_empty() && vertices.iter().any(|point| point[2] > KIT_FRONT_Z),
            DrawKind::Fixed(_)
            | DrawKind::Terrain { .. }
            | DrawKind::Particles { .. }
            | DrawKind::Shader { .. } => false,
        });
    if !rifle {
        return Err("Missing textured rifle in the soldier's hand. Check Git LFS files under assets/meshes/m4*.".into());
    }
    Ok(world)
}
