//! CPU pick against the scene's walls, solids, lights, and models.
//!
//! A wall is its box. A square solid is its box. A circle solid is its
//! cylinder. A light is a sphere of [`LIGHT_RADIUS`] metres in local space.
//! A model is its world bounding box.
//! The floor is not a target. The nearest hit along the ray wins. The ray is
//! transformed by the inverse of the object's world matrix, so a parent's
//! translation, rotation, and scale apply. A singular matrix is not a target.

use crate::{Scene, SceneHandle, Shape, Vec3};

/// Squared error allowed when `inverse * matrix` is applied to a probe point.
const INVERSE_TOLERANCE: f32 = 1.0e-8;

/// Radius of a light's pick sphere, in metres.
pub const LIGHT_RADIUS: f32 = 0.25;

/// One ray test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    /// Nearest live object. `None` is a miss.
    pub handle: Option<SceneHandle>,
    /// Distance along the ray. `None` on a miss.
    pub distance: Option<f32>,
    /// Walls, solids, lights, and models the ray was tested against.
    pub tested: u32,
}

/// Nearest object on `origin + t * direction`, `t >= 0`.
#[must_use]
pub fn pick_ray(scene: &Scene, origin: Vec3, direction: Vec3) -> Pick {
    pick_ray_with_lights(scene, origin, direction, true)
}

/// Skip light spheres when their editor handles are hidden. This allows
/// selection of the nearest visible object behind a hidden lamp.
#[must_use]
pub fn pick_ray_with_lights(scene: &Scene, origin: Vec3, direction: Vec3, include_lights: bool) -> Pick {
    if direction.length_squared() <= f32::MIN_POSITIVE {
        return Pick {
            handle: None,
            distance: None,
            tested: 0,
        };
    }
    let direction = direction.normalize();
    let mut best_t = f32::INFINITY;
    let mut best: Option<SceneHandle> = None;
    let mut tested = 0_u32;
    consider_walls(
        scene,
        origin,
        direction,
        &mut best_t,
        &mut best,
        &mut tested,
    );
    consider_solids(
        scene,
        origin,
        direction,
        &mut best_t,
        &mut best,
        &mut tested,
    );
    if include_lights {
        consider_lights(
            scene,
            origin,
            direction,
            &mut best_t,
            &mut best,
            &mut tested,
        );
    }
    consider_models(
        scene,
        origin,
        direction,
        &mut best_t,
        &mut best,
        &mut tested,
    );
    if best.is_none() {
        return Pick {
            handle: None,
            distance: None,
            tested,
        };
    }
    Pick {
        handle: best,
        distance: Some(best_t),
        tested,
    }
}

fn consider_walls(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    best_t: &mut f32,
    best: &mut Option<SceneHandle>,
    tested: &mut u32,
) {
    for index in 0..scene.wall_len() {
        let Some(handle) = scene.wall_handle(index) else {
            continue;
        };
        let Some(wall) = scene.wall_at(index) else {
            continue;
        };
        let Some((local_o, local_d)) = into_local(scene, handle, origin, direction) else {
            continue;
        };
        *tested = (*tested).saturating_add(1);
        let min = Vec3::new(
            wall.position.x - wall.half_x,
            wall.position.y + wall.base,
            wall.position.z - wall.half_z,
        );
        let max = Vec3::new(
            wall.position.x + wall.half_x,
            wall.position.y + wall.base + wall.height,
            wall.position.z + wall.half_z,
        );
        if let Some(t) = ray_aabb(local_o, local_d, min, max) {
            if t < *best_t {
                *best_t = t;
                *best = Some(handle);
            }
        }
    }
}

fn consider_solids(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    best_t: &mut f32,
    best: &mut Option<SceneHandle>,
    tested: &mut u32,
) {
    for index in 0..scene.solid_len() {
        let Some(handle) = scene.solid_handle(index) else {
            continue;
        };
        let Some(solid) = scene.solid_at(index) else {
            continue;
        };
        let Some((local_o, local_d)) = into_local(scene, handle, origin, direction) else {
            continue;
        };
        *tested = (*tested).saturating_add(1);
        let hit = match solid.shape {
            Shape::Square => {
                let half = solid.size * 0.5;
                let min = Vec3::new(
                    solid.position.x - half,
                    solid.position.y,
                    solid.position.z - half,
                );
                let max = Vec3::new(
                    solid.position.x + half,
                    solid.position.y + solid.height,
                    solid.position.z + half,
                );
                ray_aabb(local_o, local_d, min, max)
            }
            Shape::Circle => ray_cylinder(
                local_o,
                local_d,
                Vec3::new(solid.position.x, solid.position.y, solid.position.z),
                solid.size * 0.5,
                solid.height,
            ),
        };
        if let Some(t) = hit {
            if t < *best_t {
                *best_t = t;
                *best = Some(handle);
            }
        }
    }
}

fn consider_lights(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    best_t: &mut f32,
    best: &mut Option<SceneHandle>,
    tested: &mut u32,
) {
    for index in 0..scene.light_len() {
        let Some(handle) = scene.light_handle(index) else {
            continue;
        };
        let Some(light) = scene.light_at(index) else {
            continue;
        };
        let Some((local_o, local_d)) = into_local(scene, handle, origin, direction) else {
            continue;
        };
        *tested = (*tested).saturating_add(1);
        if let Some(t) = ray_sphere(local_o, local_d, light.position, LIGHT_RADIUS) {
            if t < *best_t {
                *best_t = t;
                *best = Some(handle);
            }
        }
    }
}

impl Scene {
    /// Terrain children store bounds relative to their mounting point.
    /// Other model rows carry bounds already measured in world space.
    #[must_use]
    pub fn model_world_bounds(&self, handle: SceneHandle) -> Option<([f32; 3], [f32; 3])> {
        let model = self.objects.get::<crate::Model>(handle)?;
        if model.terrain_child_id().is_none() {
            return Some((model.center, model.half));
        }
        let matrix = self.local_transform(handle).matrix();
        let [x, y, z] = model.center;
        let centre = matrix.transform_point(Vec3::new(x, y, z));
        let half = std::array::from_fn(|i| {
            matrix.cols[i].abs() * model.half[0]
                + matrix.cols[i + 4].abs() * model.half[1]
                + matrix.cols[i + 8].abs() * model.half[2]
        });
        Some(([centre.x, centre.y, centre.z], half))
    }
}

fn consider_models(
    scene: &Scene,
    origin: Vec3,
    direction: Vec3,
    best_t: &mut f32,
    best: &mut Option<SceneHandle>,
    tested: &mut u32,
) {
    for (handle, _) in scene.models() {
        let Some((center, half)) = scene.model_world_bounds(handle) else {
            continue;
        };
        *tested = (*tested).saturating_add(1);
        let min = Vec3::new(
            center[0] - half[0],
            center[1] - half[1],
            center[2] - half[2],
        );
        let max = Vec3::new(
            center[0] + half[0],
            center[1] + half[1],
            center[2] + half[2],
        );
        if let Some(t) = ray_aabb(origin, direction, min, max) {
            if t < *best_t {
                *best_t = t;
                *best = Some(handle);
            }
        }
    }
}

fn into_local(
    scene: &Scene,
    handle: SceneHandle,
    origin: Vec3,
    direction: Vec3,
) -> Option<(Vec3, Vec3)> {
    let anchor = local_position(scene, handle)?;
    let matrix = scene.world_matrix(handle);
    let inverse = matrix.inverse();
    let probe = Vec3::new(1.0, 2.0, 3.0);
    let roundtrip = (inverse * matrix).transform_point(probe);
    if (roundtrip - probe).length_squared() > INVERSE_TOLERANCE {
        return None;
    }
    let local_o = anchor + inverse.transform_point(origin);
    let local_d = inverse.transform_vector(direction);
    if local_d.length_squared() <= f32::MIN_POSITIVE {
        return None;
    }
    Some((local_o, local_d))
}

fn ray_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut t_near = 0.0_f32;
    let mut t_far = f32::INFINITY;
    let axes = [
        (origin.x, dir.x, min.x, max.x),
        (origin.y, dir.y, min.y, max.y),
        (origin.z, dir.z, min.z, max.z),
    ];
    for (origin, dir, lo, hi) in axes {
        if dir.abs() <= f32::MIN_POSITIVE {
            if origin < lo || origin > hi {
                return None;
            }
            continue;
        }
        let mut t1 = (lo - origin) / dir;
        let mut t2 = (hi - origin) / dir;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_near = t_near.max(t1);
        t_far = t_far.min(t2);
        if t_near > t_far {
            return None;
        }
    }
    if t_far < 0.0 {
        return None;
    }
    Some(t_near.max(0.0))
}

fn ray_sphere(origin: Vec3, dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let offset = origin - center;
    let quad_a = dir.dot(dir);
    if quad_a <= f32::MIN_POSITIVE {
        return None;
    }
    let quad_b = offset.dot(dir);
    let quad_c = offset.dot(offset) - radius * radius;
    let disc = quad_b * quad_b - quad_a * quad_c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let near = (-quad_b - root) / quad_a;
    if near >= 0.0 {
        return Some(near);
    }
    let far = (-quad_b + root) / quad_a;
    (far >= 0.0).then_some(far)
}

/// Upright cylinder. `base` is the centre of the bottom cap. `height` is along +Y.
fn ray_cylinder(origin: Vec3, dir: Vec3, base: Vec3, radius: f32, height: f32) -> Option<f32> {
    let offset_x = origin.x - base.x;
    let offset_z = origin.z - base.z;
    let quad_a = dir.x * dir.x + dir.z * dir.z;
    let quad_b = 2.0 * (offset_x * dir.x + offset_z * dir.z);
    let quad_c = offset_x * offset_x + offset_z * offset_z - radius * radius;
    let mut best: Option<f32> = None;
    if quad_a > f32::MIN_POSITIVE {
        let disc: f32 = quad_b * quad_b - 4.0 * quad_a * quad_c;
        if disc >= 0.0 {
            let root = disc.sqrt();
            for t in [
                (-quad_b - root) / (2.0 * quad_a),
                (-quad_b + root) / (2.0 * quad_a),
            ] {
                if t < 0.0 {
                    continue;
                }
                let y = origin.y + dir.y * t;
                if y >= base.y && y <= base.y + height {
                    best = Some(best.map_or(t, |kept: f32| kept.min(t)));
                }
            }
        }
    }
    for cap_y in [base.y, base.y + height] {
        if dir.y.abs() <= f32::MIN_POSITIVE {
            continue;
        }
        let cap_t = (cap_y - origin.y) / dir.y;
        if cap_t < 0.0 {
            continue;
        }
        let hit_x = origin.x + dir.x * cap_t - base.x;
        let hit_z = origin.z + dir.z * cap_t - base.z;
        if hit_x * hit_x + hit_z * hit_z <= radius * radius {
            best = Some(best.map_or(cap_t, |kept: f32| kept.min(cap_t)));
        }
    }
    best
}

/// Local anchor for a selectable scene primitive.
pub fn local_position(scene: &Scene, handle: SceneHandle) -> Option<Vec3> {
    if handle == scene.floor_handle() {
        return Some(scene.floor.position);
    }
    for index in 0..scene.wall_len() {
        if scene.wall_handle(index) == Some(handle) {
            return scene.wall_at(index).map(|wall| wall.position);
        }
    }
    for index in 0..scene.solid_len() {
        if scene.solid_handle(index) == Some(handle) {
            return scene.solid_at(index).map(|solid| solid.position);
        }
    }
    for index in 0..scene.light_len() {
        if scene.light_handle(index) == Some(handle) {
            return scene.light_at(index).map(|light| light.position);
        }
    }
    scene.terrain_child_id(handle)?;
    Some(scene.local_transform(handle).translation)
}
