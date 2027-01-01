#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::items_after_statements,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_midpoint,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::neg_cmp_op_on_partial_ord,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

use genos_ecs::SceneHandle;
use genos_math::{Mat4, Quat, Vec3};
use genos_physics::{step, Body, World, GRAVITY};
use std::f32::consts::{FRAC_PI_2, TAU};

use crate::codimation::Codimation;
use crate::types::{Scene, Shape, Solid};

/// Eye height of the character controller. A resting capsule keeps the eye here.
pub const CAMERA_HEIGHT: f32 = 1.7;

/// Capsule radius around the view. The eye sits at the top of the capsule.
const VIEW_RADIUS: f32 = 0.3;

/// Half-length of the capsule segment. Total height is `2 * (radius + half_height)`.
const VIEW_HALF_HEIGHT: f32 = 0.55;

/// Eye position is this far above the capsule center.
const EYE_ABOVE_CENTER: f32 = VIEW_RADIUS + VIEW_HALF_HEIGHT;

/// Floor box extends this far below y = 0. The top stays on the ground.
const FLOOR_HALF_Y: f32 = 0.25;

/// Pitch stops here, short of straight up and straight down.
pub const PITCH_LIMIT: f32 = 1.45;

const MOVE_SPEED: f32 = 4.0;
const MOUSE_SENS: f32 = 0.003;
const STICK_LOOK_SPEED: f32 = 1.8;

/// Action values for one camera step.
#[derive(Clone, Debug, Default)]
pub struct Actions {
    pub forward: f32,
    pub strafe: f32,
    pub mouse_dx: f32,
    pub mouse_dy: f32,
    pub look_x: f32,
    pub look_y: f32,
    pub capture_click: bool,
    pub escape: bool,
}

#[derive(Clone, Debug)]
pub struct Camera {
    /// Tangent of half the vertical field of view. [`DEFAULT_VIEW_TAN`] is the
    /// 60 degree lens every scene uses. A smaller value is a longer lens: the
    /// mesh viewer's orthographic view stands far back with a narrow one.
    /// The picture, the lighting's position rebuild and the frame fog follow
    /// it; reflections and the reference tracer assume the default.
    pub view_tan: f32,
    /// Distance to the far plane of the raster view in metres.
    pub far: f32,
    /// Above 0 the view is a parallel (orthographic) projection and this is
    /// half the picture's height in metres. 0 is a perspective view. The
    /// eye still has a place: the picture is what lies in front of the plane
    /// through it. The mesh viewer sets it; reflections, the fog and the
    /// reference tracer do not know it.
    pub parallel_half: f32,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Radians about the gaze axis. Positive tilts the top of the camera left.
    pub roll: f32,
    pub captured: bool,
    /// Static room colliders plus the one capsule that carries the eye.
    pub physics: World,
    /// Index of the view capsule in `physics`.
    pub view: usize,
    /// Body index of the first solid. `None` until `attach_scene`.
    solid_origin: Option<usize>,
    /// Looping paths bound to solids. The frame step drives these bodies.
    codimations: Vec<BoundCodimation>,
    /// Seconds saved until the next fixed physics step.
    step_left: f32,
}

#[derive(Clone, Debug)]
struct BoundCodimation {
    solid: usize,
    motion: Codimation,
    /// False holds the solid at its current point on the path.
    running: bool,
}

impl Camera {
    /// Opening view for the shipped scene. Depth is `z = 6`, and yaw turns the corner onto screen-right.
    pub fn opening() -> Self {
        Self::new(-6.0, 6.0, std::f32::consts::FRAC_PI_4)
    }

    /// `x` is across the ground. `z` is depth. The eye starts at `CAMERA_HEIGHT`.
    pub fn new(x: f32, z: f32, yaw: f32) -> Self {
        let position = Vec3::new(x, CAMERA_HEIGHT, z);
        let mut physics = World::new(GRAVITY);
        physics.insert(view_capsule(position));
        Self {
            view_tan: DEFAULT_VIEW_TAN,
            far: CAMERA_FAR,
            parallel_half: 0.0,
            position,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            captured: false,
            physics,
            view: 0,
            solid_origin: None,
            codimations: Vec::new(),
            step_left: 0.0,
        }
    }

    /// Bind a looping path to one solid. The solid should already sit on the first position.
    /// Returns false when `solid` is not in `scene`.
    pub fn codimate(&mut self, scene: &Scene, solid: usize, motion: Codimation) -> bool {
        if solid >= scene.solid_len() {
            return false;
        }
        if let Some(slot) = self.codimations.iter_mut().find(|slot| slot.solid == solid) {
            slot.motion = motion;
            slot.running = true;
        } else {
            self.codimations.push(BoundCodimation {
                solid,
                motion,
                running: true,
            });
        }
        self.arm_solid(solid);
        true
    }

    /// Bind a looping path to the solid named by `handle`.
    ///
    /// Returns false when the handle is not a live solid.
    pub fn codimate_handle(
        &mut self,
        scene: &Scene,
        handle: SceneHandle,
        motion: Codimation,
    ) -> bool {
        let Some(index) = scene.solid_index(handle) else {
            return false;
        };
        self.codimate(scene, index, motion)
    }

    /// Hold or resume the path on `solid`. A hold leaves the solid where it is.
    pub fn set_codimation_running(&mut self, solid: usize, running: bool) -> bool {
        let Some(slot) = self.codimations.iter_mut().find(|slot| slot.solid == solid) else {
            return false;
        };
        slot.running = running;
        if running {
            self.arm_solid(solid);
        }
        true
    }

    /// Build the room colliders, copy the water regions and clock, and place the view capsule.
    pub fn attach_scene(&mut self, scene: &Scene) {
        let mut physics = World::new(GRAVITY);
        physics.water = scene.water.clone();
        physics.water_seconds = f64::from(scene.water_seconds);
        let floor = &scene.floor;
        let place = scene.floor_translation();
        let floor_center = if same_point(place, floor.position) {
            Vec3::new(floor.position.x, -FLOOR_HALF_Y, floor.position.z)
        } else {
            Vec3::new(
                place.x,
                -FLOOR_HALF_Y + (place.y - floor.position.y),
                place.z,
            )
        };
        physics.insert(Body::cuboid(
            floor_center,
            0.0,
            Vec3::new(floor.half_x, FLOOR_HALF_Y, floor.half_z),
        ));
        for index in 0..scene.wall_len() {
            let wall = scene.wall(index);
            let center = scene.wall_point(
                index,
                Vec3::new(
                    wall.position.x,
                    wall.position.y + wall.base + wall.height * 0.5,
                    wall.position.z,
                ),
            );
            let mut body = Body::cuboid(
                center,
                0.0,
                Vec3::new(wall.half_x, wall.height * 0.5, wall.half_z),
            );
            let yaw = scene.wall_yaw(index);
            if yaw != 0.0 {
                body.orientation = Quat::from_axis_angle(Vec3::Y, yaw);
            }
            physics.insert(body);
        }
        for index in 0..scene.solid_len() {
            let solid = scene.solid(index);
            physics.insert(solid_collider_at(
                solid,
                scene.solid_point(index, solid.position),
                scene.solid_yaw(index),
            ));
        }
        self.view = physics.insert(view_capsule(self.position));
        self.solid_origin = Some(1 + scene.wall_len());
        self.physics = physics;
        let count = self.codimations.len();
        for index in 0..count {
            let solid = self.codimations[index].solid;
            self.arm_solid(solid);
        }
    }

    /// Move the eye and the view capsule together. The next step starts here.
    pub fn set_pose(&mut self, position: Vec3, yaw: f32, pitch: f32) {
        self.position = position;
        self.yaw = yaw;
        self.roll = 0.0;
        self.pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
        if let Some(body) = self.physics.bodies.get_mut(self.view) {
            body.position = position - Vec3::Y * EYE_ABOVE_CENTER;
            body.velocity = Vec3::ZERO;
            body.wish = Vec3::ZERO;
        }
    }

    /// Stop the looping path on this solid so a later step does not move it.
    pub fn release_codimation(&mut self, solid: usize) {
        self.codimations.retain(|slot| slot.solid != solid);
    }

    /// Drop the path on `solid` and keep later paths pointed at the solids that remain.
    pub fn solid_removed(&mut self, solid: usize) {
        self.codimations.retain(|slot| slot.solid != solid);
        for slot in &mut self.codimations {
            if slot.solid > solid {
                slot.solid -= 1;
            }
        }
    }

    fn arm_solid(&mut self, solid: usize) {
        let Some(origin) = self.solid_origin else {
            return;
        };
        let index = origin + solid;
        if index >= self.physics.bodies.len() || index == self.view {
            return;
        }
        let body = &mut self.physics.bodies[index];
        if body.inverse_mass == 0.0 {
            body.inverse_mass = 1.0;
        }
        body.motor = true;
        self.physics.reindex(index);
    }
}

fn view_capsule(eye: Vec3) -> Body {
    let mut body = Body::capsule(
        eye - Vec3::Y * EYE_ABOVE_CENTER,
        1.0,
        VIEW_RADIUS,
        VIEW_HALF_HEIGHT,
    );
    body.motor = true;
    body
}

fn solid_collider_at(solid: &Solid, origin: Vec3, yaw: f32) -> Body {
    match solid.shape {
        Shape::Square => {
            let half = solid.size * 0.5;
            let mut body = Body::cuboid(
                origin + Vec3::Y * center_lift(solid),
                0.0,
                Vec3::new(half, solid.height * 0.5, half),
            );
            body.orientation = Quat::from_axis_angle(Vec3::Y, yaw);
            body
        }
        Shape::Circle => {
            let radius = solid.size * 0.5;
            Body::mesh(origin, 0.0, &cylinder(radius, solid.height, 16))
        }
    }
}

fn cylinder(radius: f32, height: f32, sides: u32) -> Vec<[Vec3; 3]> {
    let mut triangles = Vec::new();
    for i in 0..sides {
        let a0 = i as f32 / sides as f32 * TAU;
        let a1 = (i + 1) as f32 / sides as f32 * TAU;
        let p0 = Vec3::new(a0.cos() * radius, 0.0, a0.sin() * radius);
        let p1 = Vec3::new(a1.cos() * radius, 0.0, a1.sin() * radius);
        let p2 = Vec3::new(p1.x, height, p1.z);
        let p3 = Vec3::new(p0.x, height, p0.z);
        triangles.push([p0, p1, p2]);
        triangles.push([p0, p2, p3]);
        triangles.push([Vec3::new(0.0, height, 0.0), p3, p2]);
        triangles.push([Vec3::ZERO, p1, p0]);
    }
    triangles
}

/// View direction. Yaw 0 looks along -Z. Positive yaw turns toward +X.
pub fn look_direction(yaw: f32, pitch: f32) -> Vec3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    Vec3::new(sy * cp, sp, -cy * cp)
}

/// Eye position, view direction, and view-capsule velocity.
///
/// The frame copies these three into the audio listener. This crate does not
/// name that listener.
#[must_use]
pub fn listener_state(camera: &Camera) -> (Vec3, Vec3, Vec3) {
    let velocity = camera
        .physics
        .bodies
        .get(camera.view)
        .map_or(Vec3::ZERO, |body| body.velocity);
    (
        camera.position,
        look_direction(camera.yaw, camera.pitch),
        velocity,
    )
}

fn same_point(world: Vec3, local: Vec3) -> bool {
    world.x.to_bits() == local.x.to_bits()
        && world.y.to_bits() == local.y.to_bits()
        && world.z.to_bits() == local.z.to_bits()
}

/// A path sample is parent-local. A root's sample is already the body position.
fn path_world(scene: &Scene, solid_index: usize, local: Vec3) -> Vec3 {
    let Some(handle) = scene.solid_handle(solid_index) else {
        return local;
    };
    let Some(matrix) = crate::hierarchy::parent_world(scene, handle) else {
        return local;
    };
    matrix.transform_point(local)
}

fn path_local(scene: &Scene, solid_index: usize, world: Vec3) -> Vec3 {
    let Some(handle) = scene.solid_handle(solid_index) else {
        return world;
    };
    let Some(matrix) = crate::hierarchy::parent_world(scene, handle) else {
        return world;
    };
    matrix.inverse().transform_point(world)
}

/// Vertical distance from a solid's scene position to its collider center.
fn center_lift(solid: &Solid) -> f32 {
    match solid.shape {
        Shape::Square => solid.height * 0.5,
        Shape::Circle => 0.0,
    }
}

/// Submit each codimation displacement for this slice. Contact still runs inside `step`.
fn drive_codimations(camera: &mut Camera, scene: &Scene, dt: f32) {
    if !(dt > 0.0) {
        return;
    }
    let gravity_y = camera.physics.gravity.y;
    let Some(origin) = camera.solid_origin else {
        return;
    };
    let count = camera.codimations.len();
    for index in 0..count {
        let solid_index = camera.codimations[index].solid;
        let lift = {
            let Some(solid) = scene.solid_at(solid_index) else {
                continue;
            };
            center_lift(solid)
        };
        let body_index = origin + solid_index;
        if body_index >= camera.physics.bodies.len() || body_index == camera.view {
            continue;
        }
        if !camera.codimations[index].running {
            let was_dynamic = {
                let body = &mut camera.physics.bodies[body_index];
                let was_dynamic = body.inverse_mass != 0.0 || body.motor;
                body.inverse_mass = 0.0;
                body.motor = false;
                body.wish = Vec3::ZERO;
                body.velocity = Vec3::ZERO;
                was_dynamic
            };
            if was_dynamic {
                camera.physics.reindex(body_index);
            }
            continue;
        }
        let before = camera.codimations[index].motion.sample();
        camera.codimations[index].motion.advance(dt);
        let after_local = camera.codimations[index].motion.sample();
        let after = path_world(scene, solid_index, after_local);
        let woke = {
            let body = &mut camera.physics.bodies[body_index];
            let woke = body.inverse_mass == 0.0;
            if woke {
                body.inverse_mass = 1.0;
            }
            body.motor = true;
            woke
        };
        if woke {
            camera.physics.reindex(body_index);
        }
        let body = &mut camera.physics.bodies[body_index];
        let current = body.position - Vec3::Y * lift;
        let mut delta = after - current;
        let path_step = (after_local - before).length();
        let distance = delta.length();
        if distance > path_step && distance > 1.0e-8 {
            delta = delta * (path_step / distance);
        }
        let velocity = delta * (1.0 / dt);
        body.wish = Vec3::new(velocity.x, 0.0, velocity.z);
        // Gravity is applied inside the step. This preset lands on the path's vertical speed.
        body.velocity.y = velocity.y - gravity_y * dt;
    }
}

fn write_codimations(camera: &Camera, scene: &mut Scene) {
    let Some(origin) = camera.solid_origin else {
        return;
    };
    for slot in &camera.codimations {
        let body_index = origin + slot.solid;
        if body_index == camera.view {
            continue;
        }
        let Some(body) = camera.physics.bodies.get(body_index) else {
            continue;
        };
        let position = body.position;
        let Some(lift) = scene.solid_at(slot.solid).map(center_lift) else {
            continue;
        };
        let local = path_local(scene, slot.solid, position - Vec3::Y * lift);
        let Some(handle) = scene.solid_handle(slot.solid) else {
            continue;
        };
        let _ = scene.move_object(handle, local.x, local.y, local.z);
    }
}

/// Integrate look by `dt`, then run fixed physics steps.
/// Move input is a desired horizontal velocity in units per second.
/// The solver runs at 1/60 s once the saved time reaches that step.
/// A shorter remainder waits for the next frame.
/// A codimated solid moves in those same steps. The resolved body position is written back.
pub fn update(camera: &mut Camera, scene: &mut Scene, actions: &Actions, dt: f32) {
    if actions.escape {
        camera.captured = false;
    } else if actions.capture_click {
        camera.captured = true;
    }

    if camera.captured {
        camera.yaw += actions.mouse_dx * MOUSE_SENS;
        camera.pitch -= actions.mouse_dy * MOUSE_SENS;
    }
    // Mouse look is a pointer delta. Stick look, movement, and codimation use seconds.
    let stepping = dt.is_finite() && dt > 0.0;
    if stepping {
        camera.yaw += actions.look_x * STICK_LOOK_SPEED * dt;
        camera.pitch += actions.look_y * STICK_LOOK_SPEED * dt;
    }
    camera.pitch = camera.pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    if !stepping {
        return;
    }

    // Ground travel ignores pitch. Right is the look direction a quarter turn toward +X.
    let forward = look_direction(camera.yaw, 0.0);
    let right = look_direction(camera.yaw + FRAC_PI_2, 0.0);
    let wish = forward * actions.forward.clamp(-1.0, 1.0) + right * actions.strafe.clamp(-1.0, 1.0);
    let speed = wish * MOVE_SPEED;
    if let Some(body) = camera.physics.bodies.get_mut(camera.view) {
        body.motor = true;
        body.wish = Vec3::new(speed.x, 0.0, speed.z);
    }

    const STEP: f32 = 1.0 / 60.0;
    camera.step_left += dt;
    let stepped = camera.step_left >= STEP;
    while camera.step_left >= STEP {
        drive_codimations(camera, scene, STEP);
        step(&mut camera.physics, STEP);
        write_codimations(camera, scene);
        camera.step_left -= STEP;
    }
    if stepped
        && camera.solid_origin.is_some()
        && !scene.water.is_empty()
        && camera.physics.water.same_columns(&scene.water)
    {
        scene.water.sync_wakes(&camera.physics.water);
        scene.water_seconds = genos_math::f32_from_f64(camera.physics.water_seconds);
    }
    if let Some(body) = camera.physics.bodies.get(camera.view) {
        camera.position = body.position + Vec3::Y * EYE_ABOVE_CENTER;
    }
}

/// Column-major view-projection for a Vulkan clip space with Y flipped.
pub fn view_proj(camera: &Camera, aspect: f32) -> [f32; 16] {
    view_proj_with_near(camera, aspect, CAMERA_NEAR)
}

/// Use the empty space in front of a perspective camera for depth precision.
pub fn view_proj_with_near(camera: &Camera, aspect: f32, near: f32) -> [f32; 16] {
    let view = view_matrix(camera);
    let proj = if camera.parallel_half > 0.0 {
        parallel(
            camera.parallel_half,
            aspect.max(0.01),
            CAMERA_NEAR,
            camera.far,
        )
    } else {
        perspective(
            camera.view_tan.max(1.0e-4),
            aspect.max(0.01),
            near,
            camera.far,
        )
    };
    (proj * view).cols
}

impl Camera {
    /// World-space right, up and forward for both projection and shading.
    #[must_use]
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = look_direction(self.yaw, self.pitch);
        let right = forward.cross(Vec3::Y);
        let right = right / right.length().max(1.0e-6);
        let up = right.cross(forward);
        let (s, c) = self.roll.sin_cos();
        (right * c + up * s, up * c - right * s, forward)
    }
}

fn view_matrix(camera: &Camera) -> Mat4 {
    let (right, up, forward) = camera.basis();
    let eye = camera.position;
    Mat4::from_cols([
        right.x,
        up.x,
        -forward.x,
        0.0,
        right.y,
        up.y,
        -forward.y,
        0.0,
        right.z,
        up.z,
        -forward.z,
        0.0,
        -right.dot(eye),
        -up.dot(eye),
        forward.dot(eye),
        1.0,
    ])
}

/// Near and far clip of the picture, in metres. The occluder box reads [`CAMERA_FAR`].
pub const CAMERA_NEAR: f32 = 0.05;
pub const CAMERA_FAR: f32 = 200.0;

/// Tangent of half of 60 degrees: the field of view of [`Camera::new`].
pub const DEFAULT_VIEW_TAN: f32 = 0.577_350_26;

fn perspective(view_tan: f32, aspect: f32, near: f32, _far: f32) -> Mat4 {
    let h = 1.0 / view_tan;
    let w = h / aspect;
    let mut cols = [0.0; 16];
    cols[0] = w;
    cols[5] = -h;
    cols[10] = 0.0;
    cols[11] = -1.0;
    cols[14] = near;
    Mat4::from_cols(cols)
}

/// A parallel projection for the same clip space as [`perspective`]: Y
/// flipped, reversed-Z depth 1 at `near` and 0 at `far`. `half_height` is in metres.
fn parallel(half_height: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let mut cols = [0.0; 16];
    cols[0] = 1.0 / (half_height * aspect);
    cols[5] = -1.0 / half_height;
    cols[10] = 1.0 / (far - near);
    cols[14] = far / (far - near);
    cols[15] = 1.0;
    Mat4::from_cols(cols)
}

/// Screen position in camera space. Top-left is `(0, 0)`. Bottom-right is `(1, 1)`.
pub fn viewport_uv(camera: &Camera, aspect: f32, world: [f32; 3]) -> Option<[f32; 2]> {
    let clip = transform_point(&view_proj(camera, aspect), world);
    if clip[3] <= 0.0 {
        return None;
    }
    let ndc_x = clip[0] / clip[3];
    let ndc_y = clip[1] / clip[3];
    Some([(ndc_x + 1.0) * 0.5, (ndc_y + 1.0) * 0.5])
}

/// Transform a point by a column-major matrix. Returns clip x, y, z, w.
pub fn transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    let clip = Mat4::from_cols(*m).transform_homogeneous(Vec3::new(p[0], p[1], p[2]));
    [clip.x, clip.y, clip.z, clip.w]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_z_perspective_maps_near_to_one_and_preserves_5cm_at_16km() {
        let mut camera = Camera::new(0.0, 0.0, 0.0);
        camera.position = Vec3::ZERO;
        let vp = view_proj(&camera, 16.0 / 9.0);

        let near_clip = transform_point(&vp, [0.0, 0.0, -CAMERA_NEAR]);
        let near_ndc = near_clip[2] / near_clip[3];
        assert!((near_ndc - 1.0).abs() < 1.0e-6, "near ndc {near_ndc}");

        let d = 100.0_f32;
        let mid_clip = transform_point(&vp, [0.0, 0.0, -d]);
        let mid_ndc = mid_clip[2] / mid_clip[3];
        assert!(
            (mid_ndc - CAMERA_NEAR / d).abs() < 1.0e-7,
            "mid ndc {mid_ndc} vs {}",
            CAMERA_NEAR / d
        );

        let c1 = transform_point(&vp, [0.0, 0.0, -16_000.0]);
        let c2 = transform_point(&vp, [0.0, 0.0, -16_000.05]);
        let z1 = c1[2] / c1[3];
        let z2 = c2[2] / c2[3];
        assert!(z1 > z2, "expected z1 ({z1}) > z2 ({z2})");
        assert!(z1.to_bits() > z2.to_bits());
    }

    #[test]
    fn reversed_z_parallel_maps_near_to_one_and_far_to_zero() {
        let mut camera = Camera::new(0.0, 0.0, 0.0);
        camera.position = Vec3::ZERO;
        camera.parallel_half = 5.0;
        let vp = view_proj(&camera, 16.0 / 9.0);

        let near_clip = transform_point(&vp, [0.0, 0.0, -CAMERA_NEAR]);
        let far_clip = transform_point(&vp, [0.0, 0.0, -camera.far]);
        assert!(
            (near_clip[2] / near_clip[3] - 1.0).abs() < 1.0e-6,
            "near {near_clip:?}"
        );
        assert!(
            (far_clip[2] / far_clip[3]).abs() < 1.0e-6,
            "far {far_clip:?}"
        );
    }
}
