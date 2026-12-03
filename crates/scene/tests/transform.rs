//! Local translation, quaternion, and scale.
//!
//! The hierarchy world matrix is the product of those local matrices. A yaw-only
//! room is the same product with scale `(1, 1, 1)` and a turn about +Y.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_jobs::Order;
use genos_math::{Mat4, Quat, Vec3};
use genos_scene::{
    load_str, set_parent, world_matrices, Floor, LocalTransform, Scene, Shape, Solid,
    Vec3 as SceneVec,
};

fn solid_at(position: Vec3) -> Solid {
    Solid {
        shape: Shape::Square,
        position,
        size: 1.0,
        height: 2.0,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

fn room(solids: Vec<Solid>) -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 4.0,
            half_z: 4.0,
            color: [1.0, 1.0, 1.0],
        },
        Vec::new(),
        solids,
        Vec::new(),
    )
}

fn near(left: f32, right: f32) -> bool {
    let scale = left.abs().max(right.abs()).max(1.0);
    (left - right).abs() <= 1.0e-4 * scale
}

fn near_vec(left: Vec3, right: Vec3) -> bool {
    near(left.x, right.x) && near(left.y, right.y) && near(left.z, right.z)
}

fn near_mat(left: Mat4, right: Mat4) -> bool {
    left.cols
        .iter()
        .zip(right.cols.iter())
        .all(|(a, b)| near(*a, *b))
}

fn mix(state: &mut u32) -> u32 {
    *state ^= state.wrapping_shl(13);
    *state ^= state.wrapping_shr(17);
    *state ^= state.wrapping_shl(5);
    *state
}

fn unit_float(state: &mut u32) -> f32 {
    let mantissa = mix(state) & 0x007f_ffff;
    f32::from_bits(0x3f00_0000 | mantissa) - 0.5
}

fn naive(slot: usize, locals: &[Mat4], parents: &[usize], guard: usize) -> Mat4 {
    let Some(local) = locals.get(slot).copied() else {
        return Mat4::IDENTITY;
    };
    if guard == 0 {
        return local;
    }
    match parents.get(slot).copied() {
        Some(parent) if parent < locals.len() && parent != slot => {
            naive(parent, locals, parents, guard - 1) * local
        }
        _ => local,
    }
}

#[test]
fn composition_matches_the_analytic_matrix() {
    let parent = LocalTransform {
        translation: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2),
        scale: Vec3::new(2.0, 1.0, 0.5),
    };
    let child = LocalTransform {
        translation: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::new(1.0, 3.0, 1.0),
    };
    let expected = parent.matrix() * child.matrix();
    let worlds = world_matrices(&[parent.matrix(), child.matrix()], &[2, 0], Order::Serial);
    let child_world = worlds.get(1).copied().expect("child");
    assert!(
        near_mat(child_world, expected),
        "world {child_world:?} expected {expected:?}"
    );
    let origin = child_world.transform_point(Vec3::ZERO);
    assert!(
        near_vec(origin, Vec3::new(1.0, 2.0, 1.0)),
        "child origin {origin:?}"
    );
}

#[test]
fn non_uniform_scale_under_a_turned_parent_is_the_matrix_product() {
    let parent = LocalTransform {
        translation: Vec3::new(0.0, 1.0, 0.0),
        rotation: Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2),
        scale: Vec3::new(2.0, 1.0, 0.5),
    };
    let child = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(1.0, 3.0, 4.0),
    };
    let worlds = world_matrices(&[parent.matrix(), child.matrix()], &[2, 0], Order::Serial);
    let child_world = worlds.get(1).copied().expect("child");
    assert!(near_mat(child_world, parent.matrix() * child.matrix()));
    let corner = child_world.transform_point(Vec3::new(1.0, 1.0, 1.0));
    let by_hand = (parent.matrix() * child.matrix()).transform_point(Vec3::new(1.0, 1.0, 1.0));
    assert!(near_vec(corner, by_hand), "{corner:?} {by_hand:?}");
    let scaled = child.matrix().transform_point(Vec3::new(1.0, 1.0, 1.0));
    assert!(near_vec(scaled, Vec3::new(1.0, 3.0, 4.0)), "{scaled:?}");
}

#[test]
fn a_rotation_is_stored_at_unit_length_and_a_repeat_writes_nothing() {
    let mut scene = room(vec![solid_at(Vec3::new(1.0, 0.0, 0.0))]);
    let handle = scene.solid_handle(0).expect("solid");
    let raw = Quat::new(1.0, 2.0, 3.0, 4.0);
    scene.set_rotation(handle, raw).expect("turn");
    let stored = scene.local_transform(handle).rotation;
    let length =
        (stored.x * stored.x + stored.y * stored.y + stored.z * stored.z + stored.w * stored.w)
            .sqrt();
    assert!(near(length, 1.0), "length {length}");
    let len = (raw.x * raw.x + raw.y * raw.y + raw.z * raw.z + raw.w * raw.w).sqrt();
    let unit = Quat::new(raw.x / len, raw.y / len, raw.z / len, raw.w / len);
    assert!(near_vec(stored.rotate(Vec3::X), unit.rotate(Vec3::X)));
    scene
        .set_rotation(handle, Quat::new(0.0, 0.0, 0.0, 0.0))
        .expect("zero");
    let identity = scene.local_transform(handle).rotation;
    assert!(near_vec(identity.rotate(Vec3::X), Vec3::X));
    let cursor = scene.object_world().clock();
    scene.set_rotation(handle, identity).expect("repeat");
    let deltas = scene.object_world().changes_since(cursor);
    assert_eq!(deltas.len(), 0, "{deltas:?}");
}

#[test]
fn the_hierarchy_world_matches_the_naive_product() {
    let mut state = 0x1234_5678_u32;
    for trial in 0..40_u32 {
        let count = 6 + wide(mix(&mut state) % 5);
        let mut locals = Vec::new();
        let mut parents = Vec::new();
        for index in 0..count {
            let translation = Vec3::new(
                unit_float(&mut state) * 4.0,
                unit_float(&mut state) * 4.0,
                unit_float(&mut state) * 4.0,
            );
            let rotation = Quat::from_axis_angle(
                Vec3::new(unit_float(&mut state), 1.0, unit_float(&mut state)),
                unit_float(&mut state),
            );
            let scale = Vec3::new(
                0.5 + unit_float(&mut state),
                0.5 + unit_float(&mut state),
                0.5 + unit_float(&mut state),
            );
            locals.push(
                LocalTransform {
                    translation,
                    rotation,
                    scale,
                }
                .matrix(),
            );
            let span = u32::try_from(index).unwrap_or(0) + 1;
            let pick = mix(&mut state) % span;
            let parent = if pick == 0 {
                count
            } else {
                usize::try_from(pick - 1).unwrap_or(0)
            };
            parents.push(parent);
        }
        let serial = world_matrices(&locals, &parents, Order::Serial);
        let parallel = world_matrices(&locals, &parents, Order::Parallel);
        for slot in 0..count {
            let by_hand = naive(slot, &locals, &parents, count);
            let serial_slot = serial.get(slot).copied().expect("serial");
            let parallel_slot = parallel.get(slot).copied().expect("parallel");
            assert!(
                near_mat(serial_slot, by_hand),
                "trial {trial} slot {slot} serial"
            );
            assert!(
                near_mat(parallel_slot, by_hand),
                "trial {trial} slot {slot} parallel"
            );
        }
    }
}

fn wide(value: u32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

#[test]
fn a_yaw_only_scene_keeps_its_world_pose() {
    let mut scene = room(vec![
        solid_at(Vec3::new(1.0, 2.0, 3.0)),
        solid_at(Vec3::new(4.0, 0.0, 0.0)),
    ]);
    let parent = scene.solid_handle(0).expect("parent");
    let child = scene.solid_handle(1).expect("child");
    scene
        .set_rotation(
            parent,
            Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2),
        )
        .expect("turn");
    set_parent(&mut scene, child, parent).expect("link");
    let place = scene.world_point(child, scene.solid(1).position);
    assert!(near_vec(place, Vec3::new(1.0, 2.0, -1.0)), "{place:?}");
    assert!(near(scene.world_yaw(child), std::f32::consts::FRAC_PI_2));

    let scripted = load_str(
        r#"
        floor(0, 0, 4, 4);
        wall(0, 2, 4, 0.2, 2);
        wall(0, -2, 4, 0.2, 2);
        solid("square", 1, 0, 0.5, 1, 0, 0);
        solid("square", -1, 0, 0.5, 0, 1, 0);
        solid("circle", 0, -1, 0.4, 0, 0, 1);
        light(0, 2, 0, 1, 1, 1);
        "#,
    )
    .expect("script");
    for index in 0..scripted.solid_len() {
        let handle = scripted.solid_handle(index).expect("solid");
        let pose = scripted.local_transform(handle);
        assert!(near_vec(pose.translation, scripted.solid(index).position));
        assert!(near_vec(pose.rotation.rotate(SceneVec::X), SceneVec::X));
        assert!(near_vec(pose.scale, SceneVec::new(1.0, 1.0, 1.0)));
        let world = scripted.world_matrix(handle);
        let origin = world.transform_point(Vec3::ZERO);
        assert!(
            near_vec(origin, scripted.solid(index).position),
            "{origin:?}"
        );
    }
}
