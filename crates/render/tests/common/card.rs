use genos_render::{identity_pose, Bounds, DrawKind, Object, World};
use genos_scene::{Floor, Scene, Vec3};

pub(super) fn empty_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -50.0, 0.0),
            half_x: 0.5,
            half_z: 0.5,
            color: [0.0, 0.0, 0.0],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = None;
    World::from_scene(scene)
}

/// A card facing the eye, centred at `(x, y)` on the plane `z`, `span` metres
/// on a side, its UVs spanning `uv` of its image.
pub(super) fn card(surface: usize, x: f32, y: f32, z: f32, span: f32, uv: f32) -> Object {
    let half = span * 0.5;
    let (left, right, low, top) = (x - half, x + half, y - half, y + half);
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [x, y, z],
            half: [half, half, 0.01],
        },
        kind: DrawKind::Mesh {
            vertices: vec![
                [left, low, z],
                [right, low, z],
                [right, top, z],
                [left, low, z],
                [right, top, z],
                [left, top, z],
            ].into(),
            normals: Default::default(),
            texcoords: vec![
                [0.0, uv],
                [uv, uv],
                [uv, 0.0],
                [0.0, uv],
                [uv, 0.0],
                [0.0, 0.0],
            ].into(),
            color: [1.0, 1.0, 1.0],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: Some(surface),
        },
    }
}
