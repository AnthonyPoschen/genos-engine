#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::excessive_precision,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::map_unwrap_or,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unreadable_literal,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Geometric light at a surface. No probe field and no gather shader.
//!
//! Direct light uses the same lamp unit as the picture: cosine over inverse square,
//! a sun as a lamp 7 m away, and a ray that stops on the first wall, solid, floor or
//! roof. An exact light is a disc. A point lamp has radius [`LAMP_RADIUS`]. The sun
//! has angular radius [`SUN_DISC`] at the 80 m target. The irradiance is the centre
//! formula times the visible fraction of that disc. Bounce is a cosine-weighted
//! hemisphere. A hit returns that surface's direct light. A miss returns the sky.

use genos_math::{Mat4, Vec3};
use genos_scene::{Scene, Shape, Solid, Wall};

const LAMBERT: f32 = 0.254647909;
const LAMP_UNIT: f32 = 72.0;
const LAMP_RADIUS: f32 = 0.1;
const PI: f32 = std::f32::consts::PI;
/// Mean solar semi-diameter, radians (IAU). The sun's shadow samples lie on this disc.
pub const SUN_DISC: f32 = 0.00465047;
/// Stratified samples on the disc for [`direct_light`]. The penumbra test asks for more.
const DISC_SAMPLES: u32 = 16;

/// Rec.709 luminance.
pub fn luminance(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Undo [`crate::mesh::tone`] on one display channel in 0..1.
pub fn linear_from_display(displayed: f32) -> f32 {
    if displayed <= 0.64 {
        return displayed.max(0.0);
    }
    let k = ((displayed - 0.64) / 0.14).clamp(0.0, 0.999);
    0.64 + 1.1 * k / (1.0 - k)
}

/// `1 - min(1, |engine - reference| / max(reference, 0.02))`. A dark reference
/// scores 0 when the picture is visibly lit.
pub fn agreement(engine_y: f32, ref_y: f32) -> f32 {
    if ref_y < 0.02 && engine_y > 0.06 {
        return 0.0;
    }
    let err = (engine_y - ref_y).abs() / ref_y.max(0.02);
    1.0 - err.min(1.0)
}

/// How many surface hits a bounce path may take. The picture's probes feed themselves,
/// so the reference keeps diffuse hops until a further hop stops moving the result.
const BOUNCE_HITS: u32 = 6;
/// Cosine samples in the first hemisphere. Later hops take one sample each.
/// A lamp against the ceiling lights a small patch, so the set has to be fine
/// enough to land in that patch or the floor under it comes out too dark.
const HEMISPHERE_SAMPLES: u32 = 1024;

/// Linear shaded radiance at `point` on a face with `normal` and `albedo`.
/// This is the value before the tone curve: albedo × BRDF × (direct + π × bounce).
pub fn radiance(scene: &Scene, point: [f32; 3], normal: [f32; 3], albedo: [f32; 3]) -> [f32; 3] {
    radiance_hits(scene, point, normal, albedo, BOUNCE_HITS)
}

/// Same as [`radiance`], with an explicit hop count. `hits` of 1 is the light that
/// leaves the first surface a ray meets. Each extra hit lets that surface see one more hop.
pub fn radiance_hits(
    scene: &Scene,
    point: [f32; 3],
    normal: [f32; 3],
    albedo: [f32; 3],
    hits: u32,
) -> [f32; 3] {
    let origin = add(point, scale(normal, 0.02));
    let direct = direct_light(scene, origin, normal);
    let bounce = scale(hemisphere(scene, origin, normal, hits), PI);
    mul(albedo, scale(add(direct, bounce), LAMBERT))
}

/// Shadowed light from every lamp at `origin` (already lifted off its face), in the
/// picture's lamp unit: what `radiance` adds before the bounce.
pub fn direct_light(scene: &Scene, origin: [f32; 3], normal: [f32; 3]) -> [f32; 3] {
    direct_light_in(scene, scene, origin, normal)
}

/// What a tracer sees: the analytic shapes of a [`Scene`], its triangles
/// ([`crate::SceneMesh`]) or a glTF model's ([`crate::GltfSurface`]). Lamps and
/// the sky always come from the scene.
pub trait Surfaces: Sync {
    /// The first surface along `dir` within `reach`; the normal faces the ray.
    fn first_hit(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit>;
    /// True when something lies between `from` and `to`.
    fn blocked(&self, from: [f32; 3], to: [f32; 3]) -> bool;
    /// True when `p` is inside a solid (gets no direct light). Meshes say no: a
    /// closed one-sided mesh already hides its inside from every ray.
    fn inside(&self, _p: [f32; 3]) -> bool {
        false
    }
}

impl Surfaces for Scene {
    fn first_hit(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
        trace(self, origin, dir, reach)
    }
    fn blocked(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        occluded(self, from, to)
    }
    fn inside(&self, p: [f32; 3]) -> bool {
        point_inside(self, p)
    }
}

impl Surfaces for crate::gltf_surface::GltfSurface {
    fn first_hit(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
        self.trace(origin, dir, reach)
    }
    fn blocked(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.occluded(from, to)
    }
}

impl Surfaces for crate::scene_mesh::SceneMesh {
    fn first_hit(&self, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
        self.trace(origin, dir, reach)
    }
    fn blocked(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.occluded(from, to)
    }
}

/// [`direct_light`] from `scene`'s lamps, with shadows from `surfaces`.
///
/// Each light is a disc. The irradiance is the centre point formula times the
/// fraction of the disc that is not blocked. A fully lit point matches the
/// old point lamp. A fully covered disc adds nothing.
pub fn direct_light_in(
    scene: &Scene,
    surfaces: &dyn Surfaces,
    origin: [f32; 3],
    normal: [f32; 3],
) -> [f32; 3] {
    direct_light_disc(scene, surfaces, origin, normal, DISC_SAMPLES)
}

/// [`direct_light_in`] with `samples` stratified points on each disc.
///
/// `samples` is rounded up to a square. The picture's shader draws one point
/// per frame and keeps the mean. This is the integral that mean converges to.
pub fn direct_light_samples(
    scene: &Scene,
    origin: [f32; 3],
    normal: [f32; 3],
    samples: u32,
) -> [f32; 3] {
    direct_light_disc(scene, scene, origin, normal, samples.max(1))
}

fn direct_light_disc(
    scene: &Scene,
    surfaces: &dyn Surfaces,
    origin: [f32; 3],
    normal: [f32; 3],
    samples: u32,
) -> [f32; 3] {
    if surfaces.inside(origin) {
        return [0.0; 3];
    }
    let mut sum = [0.0; 3];
    for index in 0..scene.light_len() {
        let color = scene.light(index).color;
        let (toward, dist2, target) = lamp_toward(scene, index, origin);
        let nd = dot(toward, normal) * spotlight_weight(scene, index, toward, dist2);
        if nd <= 0.0 {
            continue;
        }
        let vis = disc_fraction(
            surfaces,
            origin,
            target,
            disc_radius(scene.light(index), origin, target),
            samples,
        );
        if vis <= 0.0 {
            continue;
        }
        let scale_l = nd * LAMP_UNIT / dist2.max(LAMP_RADIUS * LAMP_RADIUS) * vis;
        sum = add(sum, scale(color, scale_l));
    }
    sum
}

/// Each lamp that reaches `origin`: the unit direction toward its centre and
/// the irradiance it lands with (cosine included, the picture's lamp unit,
/// times the visible fraction of its disc). The sum of the irradiances is
/// [`direct_light_in`]. The reference tracer weights each lamp by a specular
/// lobe with these. The direction stays the centre.
pub fn lamps_in(
    scene: &Scene,
    surfaces: &dyn Surfaces,
    origin: [f32; 3],
    normal: [f32; 3],
) -> Vec<([f32; 3], [f32; 3])> {
    if surfaces.inside(origin) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0..scene.light_len() {
        let color = scene.light(index).color;
        let (toward, dist2, target) = lamp_toward(scene, index, origin);
        let nd = dot(toward, normal) * spotlight_weight(scene, index, toward, dist2);
        if nd <= 0.0 {
            continue;
        }
        let vis = disc_fraction(
            surfaces,
            origin,
            target,
            disc_radius(scene.light(index), origin, target),
            DISC_SAMPLES,
        );
        if vis <= 0.0 {
            continue;
        }
        let scale_l = nd * LAMP_UNIT / dist2.max(LAMP_RADIUS * LAMP_RADIUS) * vis;
        out.push((toward, scale(color, scale_l)));
    }
    out
}

/// True when `p` is strictly inside `solid` (the test [`Surfaces::inside`] uses).
pub fn solid_contains(solid: &Solid, yaw: f32, p: [f32; 3]) -> bool {
    inside_solid_local(p, solid, yaw)
}

fn disc_radius(light: &genos_scene::Light, origin: [f32; 3], target: [f32; 3]) -> f32 {
    if light.direction.length_squared() > 1.0e-8 {
        return length(sub(target, origin)) * SUN_DISC.tan();
    }
    LAMP_RADIUS
}

/// One uniform point on the disc of `radius` about `centre`, perpendicular to
/// the ray from `origin`. `u` and `v` are in [0, 1). Area measure is `u` under
/// the square root (PBRT, uniform disc, pdf 1/(π R²)).
fn disc_aim(origin: [f32; 3], centre: [f32; 3], radius: f32, u: f32, v: f32) -> [f32; 3] {
    let axis = sub(centre, origin);
    let dist = length(axis);
    if dist < 1.0e-4 {
        return centre;
    }
    let axis = scale(axis, 1.0 / dist);
    let r = radius * u.sqrt();
    let (s, c) = (v * std::f32::consts::TAU).sin_cos();
    let helper = if axis[1].abs() > 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let tx = normalize(cross(helper, axis));
    let ty = cross(axis, tx);
    add(centre, scale(add(scale(tx, c), scale(ty, s)), r))
}

/// Side of the stratified grid. `round(sqrt(samples))`, in integers, so a
/// perfect square stays that root and a half step rounds away from zero.
fn disc_side(samples: u32) -> u32 {
    let floor = samples.isqrt().max(1);
    let next = floor.saturating_add(1);
    let under = samples.saturating_sub(floor.saturating_mul(floor));
    let over = next.saturating_mul(next).saturating_sub(samples);
    if over < under {
        next
    } else {
        floor
    }
}

fn disc_fraction(
    surfaces: &dyn Surfaces,
    origin: [f32; 3],
    centre: [f32; 3],
    radius: f32,
    samples: u32,
) -> f32 {
    let side = disc_side(samples);
    let total = side.saturating_mul(side).max(1);
    let mut lit = 0u32;
    for j in 0..side {
        for i in 0..side {
            let u = (i as f32 + 0.5) / side as f32;
            let v = (j as f32 + 0.5) / side as f32;
            let aim = disc_aim(origin, centre, radius, u, v);
            if !surfaces.blocked(origin, aim) {
                lit += 1;
            }
        }
    }
    lit as f32 / total as f32
}

/// `solid_contains` after moving `p` into solid `index`'s world frame.
pub fn solid_contains_at(scene: &Scene, index: usize, p: [f32; 3]) -> bool {
    inside_solid(scene, index, p)
}

pub(crate) fn lamp_toward(
    scene: &Scene,
    index: usize,
    origin: [f32; 3],
) -> ([f32; 3], f32, [f32; 3]) {
    let direction = spin_light(scene.light(index).direction, scene.light_yaw(index));
    let span = direction.length_squared();
    if span > 1.0e-8 {
        let toward = scale(xyz(direction), -1.0 / span.sqrt());
        return (toward, 49.0, add(origin, scale(toward, 80.0)));
    }
    let position = scene.light(index).position;
    let place = scene.light_translation(index);
    let at = if same_point(place, position) {
        position
    } else {
        place
    };
    let toward = sub(xyz(at), origin);
    let dist = length(toward).max(1.0e-4);
    let dir = scale(toward, 1.0 / dist);
    (dir, dist * dist, xyz(at))
}

fn spotlight_weight(scene: &Scene, index: usize, toward: [f32; 3], dist2: f32) -> f32 {
    let Some(spot) = scene.spotlight(index) else {
        return 1.0;
    };
    let smooth = |x: f32| {
        let t = x.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let cosine = -dot(xyz(spot.axis), toward);
    let angular = if spot.soft_spill {
        let x = (2.0 * (1.0 - cosine) / (1.0 - spot.outer_cos) - 1.0).max(0.0);
        smooth(2.0 * cosine) * (0.0012 + 0.9988 / (1.0 + 7.0 * x * x))
    } else {
        smooth((cosine - spot.outer_cos) * 2.0 / (1.0 - spot.outer_cos))
    };
    angular * smooth((1.0 - dist2.sqrt() / spot.range_m) * 5.0)
}

fn spin_light(direction: genos_scene::Vec3, yaw: f32) -> genos_scene::Vec3 {
    if yaw == 0.0 {
        return direction;
    }
    let (sin, cos) = yaw.sin_cos();
    genos_scene::Vec3::new(
        direction.x * cos + direction.z * sin,
        direction.y,
        -direction.x * sin + direction.z * cos,
    )
}

fn same_point(world: genos_scene::Vec3, local: genos_scene::Vec3) -> bool {
    world.x.to_bits() == local.x.to_bits()
        && world.y.to_bits() == local.y.to_bits()
        && world.z.to_bits() == local.z.to_bits()
}

/// Mean incoming radiance over a cosine hemisphere.
/// `hits` is how many surfaces a path may shade. After the first hop each path
/// follows one cosine sample, so the cost stays linear in the hop count.
fn hemisphere(scene: &Scene, origin: [f32; 3], normal: [f32; 3], hits: u32) -> [f32; 3] {
    let n = HEMISPHERE_SAMPLES;
    let mut sum = [0.0; 3];
    for i in 0..n {
        let dir = cosine_dir(i, n, normal);
        sum = add(sum, path_in(scene, origin, dir, hits, i));
    }
    scale(sum, 1.0 / n as f32)
}

/// How many cosine samples from `point` land within 8 degrees of `target`, and the
/// brightest direct outgoing among those samples. Zero samples means the set misses it.
pub fn samples_toward(
    scene: &Scene,
    point: [f32; 3],
    normal: [f32; 3],
    target: [f32; 3],
) -> (u32, f32) {
    let origin = add(point, scale(normal, 0.02));
    let aim = normalize(sub(target, origin));
    let n = HEMISPHERE_SAMPLES;
    let mut count = 0u32;
    let mut peak = 0.0_f32;
    for i in 0..n {
        let dir = cosine_dir(i, n, normal);
        if dot(dir, aim) < 0.990 {
            // about 8 degrees
            continue;
        }
        count += 1;
        let Some(hit) = trace(scene, origin, dir, 80.0) else {
            continue;
        };
        let at = add(hit.point, scale(hit.normal, 0.02));
        let y = luminance(mul(
            hit.albedo,
            scale(direct_light(scene, at, hit.normal), LAMBERT),
        ));
        peak = peak.max(y);
    }
    (count, peak)
}

/// Brightest and mean direct-only outgoing luminance of the first surfaces seen
/// from `point`. Used to see whether a small hot spot is in the sample set.
pub fn first_outgoing(scene: &Scene, point: [f32; 3], normal: [f32; 3]) -> (f32, f32, u32) {
    let origin = add(point, scale(normal, 0.02));
    let n = HEMISPHERE_SAMPLES;
    let mut sum = 0.0;
    let mut peak = 0.0_f32;
    let mut hits = 0u32;
    for i in 0..n {
        let dir = cosine_dir(i, n, normal);
        let Some(hit) = trace(scene, origin, dir, 80.0) else {
            continue;
        };
        hits += 1;
        let at = add(hit.point, scale(hit.normal, 0.02));
        let y = luminance(mul(
            hit.albedo,
            scale(direct_light(scene, at, hit.normal), LAMBERT),
        ));
        sum += y;
        peak = peak.max(y);
    }
    (peak, sum / n as f32, hits)
}

/// Radiance arriving along `dir`. A hit returns the light leaving that surface.
fn path_in(scene: &Scene, origin: [f32; 3], dir: [f32; 3], hits: u32, seed: u32) -> [f32; 3] {
    if hits == 0 {
        return [0.0; 3];
    }
    let Some(hit) = trace(scene, origin, dir, 80.0) else {
        return scene.sky.as_ref().map(|sky| sky.color).unwrap_or([0.0; 3]);
    };
    let origin = add(hit.point, scale(hit.normal, 0.02));
    let direct = direct_light(scene, origin, hit.normal);
    let next = if hits <= 1 {
        [0.0; 3]
    } else {
        let dir = cosine_dir(
            seed.wrapping_add(hits.wrapping_mul(17)),
            HEMISPHERE_SAMPLES,
            hit.normal,
        );
        scale(
            path_in(
                scene,
                origin,
                dir,
                hits - 1,
                seed ^ hits.wrapping_mul(0x9E37),
            ),
            PI,
        )
    };
    mul(hit.albedo, scale(add(direct, next), LAMBERT))
}

/// The first surface a ray meets.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    /// Diffuse albedo: paint, or a glTF base colour × (1 − metallic).
    pub albedo: [f32; 3],
    /// Emitted radiance. Zero on analytic shapes.
    pub emissive: [f32; 3],
    /// True for glTF PBR surfaces (exact `1 / pi` diffuse BRDF); false for
    /// analytic shapes (`0.8 / pi` white-paint BRDF).
    pub pbr: bool,
}

/// The first floor, roof, wall or solid face along `dir` from `origin`, within `reach`.
pub fn trace(scene: &Scene, origin: [f32; 3], dir: [f32; 3], reach: f32) -> Option<Hit> {
    let mut best_t = reach;
    let mut best: Option<Hit> = None;
    let consider =
        |t: f32, normal: [f32; 3], albedo: [f32; 3], best_t: &mut f32, best: &mut Option<Hit>| {
            if t > 1.0e-3 && t < *best_t {
                *best_t = t;
                *best = Some(Hit {
                    point: add(origin, scale(dir, t)),
                    normal,
                    albedo,
                    emissive: [0.0; 3],
                    pbr: false,
                });
            }
        };
    if dir[1].abs() > 1.0e-8 {
        let t = (0.0 - origin[1]) / dir[1];
        let p = add(origin, scale(dir, t));
        if on_floor(scene, p[0], p[2]) {
            let n = if origin[1] >= 0.0 {
                [0.0, 1.0, 0.0]
            } else {
                [0.0, -1.0, 0.0]
            };
            consider(t, n, scene.floor.color, &mut best_t, &mut best);
        }
    }
    if let Some(ceiling) = &scene.ceiling {
        if dir[1].abs() > 1.0e-8 {
            let t = (ceiling.height - origin[1]) / dir[1];
            let p = add(origin, scale(dir, t));
            if on_floor(scene, p[0], p[2]) {
                let n = if origin[1] >= ceiling.height {
                    [0.0, 1.0, 0.0]
                } else {
                    [0.0, -1.0, 0.0]
                };
                consider(t, n, ceiling.color, &mut best_t, &mut best);
            }
        }
    }
    for index in 0..scene.wall_len() {
        if let Some((t, n)) = hit_wall(scene, index, origin, dir, best_t) {
            consider(t, n, scene.wall(index).color, &mut best_t, &mut best);
        }
    }
    for index in 0..scene.solid_len() {
        if let Some((t, n)) = hit_solid(scene, index, origin, dir, best_t) {
            consider(t, n, scene.solid(index).color, &mut best_t, &mut best);
        }
    }
    best
}

/// Where a ray from `from` toward `point` first lands, and that surface's direct luminance.
pub fn ray_land(scene: &Scene, from: [f32; 3], point: [f32; 3]) -> Option<([f32; 3], f32)> {
    let delta = sub(point, from);
    let dist = length(delta);
    let hit = trace(
        scene,
        from,
        scale(delta, 1.0 / dist.max(1.0e-6)),
        dist + 1.0,
    )?;
    let at = add(hit.point, scale(hit.normal, 0.02));
    let y = luminance(mul(
        hit.albedo,
        scale(direct_light(scene, at, hit.normal), LAMBERT),
    ));
    Some((hit.point, y))
}

/// True when a ray from `from` meets `point` before any other surface.
pub fn sees(scene: &Scene, from: [f32; 3], point: [f32; 3]) -> bool {
    let delta = sub(point, from);
    let dist = length(delta);
    if dist < 1.0e-3 {
        return true;
    }
    match trace(scene, from, scale(delta, 1.0 / dist), dist + 0.05) {
        None => true,
        Some(hit) => length(sub(hit.point, point)) < 0.25,
    }
}

fn occluded(scene: &Scene, from: [f32; 3], to: [f32; 3]) -> bool {
    let delta = sub(to, from);
    let dist = length(delta);
    if dist < 1.0e-3 {
        return false;
    }
    trace(scene, from, scale(delta, 1.0 / dist), dist - 1.0e-3).is_some()
}

fn on_floor(scene: &Scene, x: f32, z: f32) -> bool {
    let half_x = scene.floor.half_x;
    let half_z = scene.floor.half_z;
    let position = scene.floor.position;
    let place = scene.floor_translation();
    let (fx, fz) = if same_point(place, position) {
        (position.x, position.z)
    } else {
        (place.x, place.z)
    };
    (x - fx).abs() <= half_x + 0.05 && (z - fz).abs() <= half_z + 0.05
}

fn point_inside(scene: &Scene, p: [f32; 3]) -> bool {
    if p[1] < -0.02 {
        return false;
    }
    for index in 0..scene.wall_len() {
        if inside_wall(scene, index, p) {
            return true;
        }
    }
    for index in 0..scene.solid_len() {
        if inside_solid(scene, index, p) {
            return true;
        }
    }
    false
}

fn world_to_local(matrix: Mat4, anchor: Vec3, p: [f32; 3]) -> [f32; 3] {
    let local = matrix
        .inverse()
        .transform_point(Vec3::new(p[0], p[1], p[2]))
        + anchor;
    [local.x, local.y, local.z]
}

fn world_to_local_dir(matrix: Mat4, dir: [f32; 3]) -> [f32; 3] {
    let d = matrix
        .inverse()
        .transform_vector(Vec3::new(dir[0], dir[1], dir[2]));
    [d.x, d.y, d.z]
}

fn local_to_world_normal(matrix: Mat4, normal: [f32; 3]) -> [f32; 3] {
    let n = Vec3::new(normal[0], normal[1], normal[2]);
    let c = matrix.inverse().cols;
    let world = Vec3::new(
        Vec3::new(c[0], c[1], c[2]).dot(n),
        Vec3::new(c[4], c[5], c[6]).dot(n),
        Vec3::new(c[8], c[9], c[10]).dot(n),
    );
    let len = world.length();
    if len <= 1.0e-12 {
        return normal;
    }
    let u = world * (1.0 / len);
    [u.x, u.y, u.z]
}

fn inside_wall(scene: &Scene, index: usize, p: [f32; 3]) -> bool {
    let wall = scene.wall(index);
    let Some(handle) = scene.wall_handle(index) else {
        return inside_wall_local(p, wall);
    };
    let local = world_to_local(scene.world_matrix(handle), wall.position, p);
    inside_wall_local(local, wall)
}

fn inside_wall_local(p: [f32; 3], wall: &Wall) -> bool {
    // Strictly inside. A sample lifted 0.02 m off a face must stay outside, or the
    // underside of a roof reads as inside the slab and loses its lamp.
    p[1] > wall.base + 1.0e-4
        && p[1] < wall.base + wall.height - 1.0e-4
        && (p[0] - wall.position.x).abs() < wall.half_x - 1.0e-4
        && (p[2] - wall.position.z).abs() < wall.half_z - 1.0e-4
}

fn inside_solid(scene: &Scene, index: usize, p: [f32; 3]) -> bool {
    let solid = scene.solid(index);
    let Some(handle) = scene.solid_handle(index) else {
        return inside_solid_local(p, solid, 0.0);
    };
    let local = world_to_local(scene.world_matrix(handle), solid.position, p);
    inside_solid_local(local, solid, 0.0)
}

fn inside_solid_local(p: [f32; 3], solid: &Solid, yaw: f32) -> bool {
    if p[1] <= 1.0e-4 || p[1] >= solid.height - 1.0e-4 {
        return false;
    }
    let (x, z) = local_xz(p[0], p[2], solid, yaw);
    let half = solid.size * 0.5 - 1.0e-4;
    match solid.shape {
        Shape::Square => x.abs() < half && z.abs() < half,
        Shape::Circle => x * x + z * z < half * half,
    }
}

fn hit_wall(
    scene: &Scene,
    index: usize,
    origin: [f32; 3],
    dir: [f32; 3],
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    let wall = scene.wall(index);
    let Some(handle) = scene.wall_handle(index) else {
        return hit_wall_local(origin, dir, wall, t_max);
    };
    let matrix = scene.world_matrix(handle);
    let local_o = world_to_local(matrix, wall.position, origin);
    let local_d = world_to_local_dir(matrix, dir);
    let (t, normal) = hit_wall_local(local_o, local_d, wall, t_max)?;
    Some((t, local_to_world_normal(matrix, normal)))
}

fn hit_wall_local(
    origin: [f32; 3],
    dir: [f32; 3],
    wall: &Wall,
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    let min = [
        wall.position.x - wall.half_x,
        wall.base,
        wall.position.z - wall.half_z,
    ];
    let max = [
        wall.position.x + wall.half_x,
        wall.base + wall.height,
        wall.position.z + wall.half_z,
    ];
    hit_box(origin, dir, min, max, t_max)
}

fn hit_solid(
    scene: &Scene,
    index: usize,
    origin: [f32; 3],
    dir: [f32; 3],
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    let solid = scene.solid(index);
    let Some(handle) = scene.solid_handle(index) else {
        return hit_solid_local(origin, dir, solid, 0.0, t_max);
    };
    let matrix = scene.world_matrix(handle);
    let local_o = world_to_local(matrix, solid.position, origin);
    let local_d = world_to_local_dir(matrix, dir);
    let (t, normal) = hit_solid_local(local_o, local_d, solid, 0.0, t_max)?;
    Some((t, local_to_world_normal(matrix, normal)))
}

fn hit_solid_local(
    origin: [f32; 3],
    dir: [f32; 3],
    solid: &Solid,
    yaw: f32,
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    match solid.shape {
        Shape::Circle => hit_cylinder(origin, dir, solid, yaw, t_max),
        Shape::Square => {
            let (ox, oz) = local_xz(origin[0], origin[2], solid, yaw);
            let (dx, dz) = local_dir(dir[0], dir[2], yaw);
            let half = solid.size * 0.5;
            let local_o = [ox, origin[1], oz];
            let local_d = [dx, dir[1], dz];
            let (t, mut n) = hit_box(
                local_o,
                local_d,
                [-half, 0.0, -half],
                [half, solid.height, half],
                t_max,
            )?;
            n = world_dir(n[0], n[2], yaw, n[1]);
            Some((t, n))
        }
    }
}

fn hit_cylinder(
    origin: [f32; 3],
    dir: [f32; 3],
    solid: &Solid,
    yaw: f32,
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    let (ox, oz) = local_xz(origin[0], origin[2], solid, yaw);
    let (dx, dz) = local_dir(dir[0], dir[2], yaw);
    let radius = solid.size * 0.5;
    let a = dx * dx + dz * dz;
    let b = 2.0 * (ox * dx + oz * dz);
    let c = ox * ox + oz * oz - radius * radius;
    let mut best: Option<(f32, [f32; 3])> = None;
    if a > 1.0e-8 {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let root = disc.sqrt();
            for sign in [-1.0, 1.0] {
                let t = (-b + sign * root) / (2.0 * a);
                if t > 1.0e-3 && t < t_max {
                    let y = origin[1] + dir[1] * t;
                    if (0.0..=solid.height).contains(&y) {
                        let px = ox + dx * t;
                        let pz = oz + dz * t;
                        let len = (px * px + pz * pz).sqrt().max(1.0e-4);
                        let n = world_dir(px / len, pz / len, yaw, 0.0);
                        if best.map(|(bt, _)| t < bt).unwrap_or(true) {
                            best = Some((t, n));
                        }
                    }
                }
            }
        }
    }
    if dir[1].abs() > 1.0e-8 {
        for (height, ny) in [(0.0, -1.0), (solid.height, 1.0)] {
            let t = (height - origin[1]) / dir[1];
            if t > 1.0e-3 && t < t_max && best.map(|(bt, _)| t < bt).unwrap_or(true) {
                let x = ox + dx * t;
                let z = oz + dz * t;
                if x * x + z * z <= radius * radius {
                    best = Some((t, [0.0, ny, 0.0]));
                }
            }
        }
    }
    best
}

fn hit_box(
    origin: [f32; 3],
    dir: [f32; 3],
    min: [f32; 3],
    max: [f32; 3],
    t_max: f32,
) -> Option<(f32, [f32; 3])> {
    let mut t0 = 0.0;
    let mut t1 = t_max;
    let mut normal = [0.0, 1.0, 0.0];
    for axis in 0..3 {
        let inv = if dir[axis].abs() < 1.0e-8 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        } else {
            1.0 / dir[axis]
        };
        let mut ta = (min[axis] - origin[axis]) * inv;
        let mut tb = (max[axis] - origin[axis]) * inv;
        // The face a ray enters faces against it.
        let mut n = [0.0; 3];
        n[axis] = -dir[axis].signum();
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        if ta > t0 {
            t0 = ta;
            normal = n;
        }
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    if t0 <= 1.0e-3 {
        return None;
    }
    Some((t0, normal))
}

fn local_xz(x: f32, z: f32, solid: &Solid, yaw: f32) -> (f32, f32) {
    let dx = x - solid.position.x;
    let dz = z - solid.position.z;
    let (s, c) = yaw.sin_cos();
    (dx * c - dz * s, dx * s + dz * c)
}

fn local_dir(dx: f32, dz: f32, yaw: f32) -> (f32, f32) {
    let (s, c) = yaw.sin_cos();
    (dx * c - dz * s, dx * s + dz * c)
}

fn world_dir(lx: f32, lz: f32, yaw: f32, y: f32) -> [f32; 3] {
    let (s, c) = yaw.sin_cos();
    [lx * c + lz * s, y, -lx * s + lz * c]
}

fn cosine_dir(i: u32, n: u32, normal: [f32; 3]) -> [f32; 3] {
    let u = ((i % n.max(1)) as f32 + 0.5) / n.max(1) as f32;
    let v = (i as f32 * 0.754877666).fract();
    let r = u.sqrt();
    let phi = 2.0 * PI * v;
    let local = [r * phi.cos(), (1.0 - u).sqrt(), r * phi.sin()];
    let up = if normal[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let tangent = normalize(cross(up, normal));
    let bitangent = cross(normal, tangent);
    normalize(add(
        add(scale(tangent, local[0]), scale(normal, local[1])),
        scale(bitangent, local[2]),
    ))
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn mul(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = length(a).max(1.0e-8);
    scale(a, 1.0 / len)
}

fn xyz(v: genos_scene::Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_scene::{Floor, Light, Scene, Solid, Vec3, Wall};

    fn room(lights: Vec<Light>, walls: Vec<Wall>, solids: Vec<Solid>) -> Scene {
        {
            let mut __scene = Scene::from_lists(
                Floor {
                    position: Vec3::ZERO,
                    half_x: 8.0,
                    half_z: 8.0,
                    color: [1.0, 1.0, 1.0],
                },
                walls,
                solids,
                lights,
            );
            __scene.ceiling = None;
            __scene.sky = None;
            __scene.lighting = genos_scene::LightingSettings::default();
            __scene.debug = genos_scene::DebugSettings::default();
            __scene.fps_counter = genos_scene::FpsCounterSettings::default();
            __scene.event_loop = genos_scene::EventLoopSettings::default();
            __scene.reflections = genos_scene::ReflectionSettings::default();
            __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
            __scene.fog = genos_scene::FogSettings::default();
            __scene.menu = genos_scene::MenuSettings::default();
            __scene.particles = genos_scene::ParticleSettings::default();
            __scene
        }
    }

    #[test]
    fn foreground_rises_into_the_headlight_without_a_dark_gap() {
        let lamp = Light {
            position: Vec3::new(0., 1., 0.),
            color: [24., 21., 16.],
            direction: Vec3::ZERO,
        };
        let mut scene = room(vec![lamp], vec![], vec![]);
        let axis = Vec3::new(0., -0.08, -1.);
        let road = |s: &Scene, ahead: f32, side: f32| {
            direct_light(s, [side, 0., -ahead], [0., 1., 0.])[0]
        };
        assert!(scene.aim_spotlight(0, axis, 22., 45.));
        let core = road(&scene, 4., 0.);
        assert!(core > 0.);
        assert_eq!(road(&scene, 0.5, 1.), 0.);
        assert!(scene.aim_headlight(0, axis, 22., 45.));
        assert_eq!(road(&scene, 4., 0.), core);
        assert_eq!(road(&scene, -1., 0.), 0.);
        let mut previous = 0.;
        for step in 1_u16..=25 {
            let next = road(&scene, f32::from(step) / 10., 0.);
            assert!(next > previous, "at {step} dm, {next} after {previous}");
            previous = next;
        }
        let side = road(&scene, 0.5, 1.);
        assert!(side > 0. && side < road(&scene, 0.5, 0.));
    }

    #[test]
    fn spotlight_follows_its_lamp_and_fades_at_the_edge_and_range() {
        let lamp = Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [1.0; 3],
            direction: Vec3::ZERO,
        };
        let mut scene = room(vec![lamp.clone(), lamp], vec![], vec![]);
        assert!(scene.aim_spotlight(1, -Vec3::Y, 30.0, 5.0));
        scene.remove_light(0);
        assert!(!scene.aim_spotlight(0, Vec3::ZERO, 30.0, 5.0));
        let floor = |s: &Scene, x| direct_light(s, [x, 0.0, 0.0], [0.0, 1.0, 0.0])[0];
        let axis = floor(&scene, 0.0);
        assert!(axis > 0.0);
        let edge = floor(&scene, 1.0);
        assert!(edge > 0.0 && edge < axis * 0.5);
        assert_eq!(floor(&scene, 2.0), 0.0);
        assert!(scene.aim_spotlight(0, Vec3::X, 30.0, 5.0));
        assert_eq!(floor(&scene, 0.0), 0.0);
        assert!(floor(&scene, 4.0) > 0.0);
        assert_eq!(floor(&scene, 6.0), 0.0);
        scene.clear_spotlight(0);
        assert_eq!(floor(&scene, 0.0), axis);
    }

    #[test]
    fn a_lamp_lights_the_floor_and_a_wall_blocks_it() {
        let lamp = Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        };
        let open = room(vec![lamp.clone()], Vec::new(), Vec::new());
        let lit = radiance(&open, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
        assert!(luminance(lit) > 0.2, "{lit:?}");
        let wall = Wall {
            position: Vec3::new(0.0, 0.0, 1.0),
            half_x: 2.0,
            half_z: 0.1,
            height: 3.0,
            base: 0.0,
            color: [1.0, 1.0, 1.0],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let blocked = room(vec![lamp], vec![wall], Vec::new());
        let shadow = radiance(&blocked, [0.0, 0.0, 2.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
        assert!(
            luminance(shadow) < luminance(lit) * 0.25,
            "shadow {shadow:?} lit {lit:?}"
        );
    }

    #[test]
    fn a_lit_wall_bounces_onto_a_floor_the_lamp_cannot_see() {
        let lamp = Light {
            position: Vec3::new(0.0, 1.5, -1.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        };
        let wall = Wall {
            position: Vec3::new(0.0, 0.0, 0.0),
            half_x: 2.0,
            half_z: 0.1,
            height: 3.0,
            base: 0.0,
            color: [1.0, 1.0, 1.0],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        // A post between the lamp and the floor point shades it; the lit face of
        // the wall in front of it bounces light back.
        let post = Solid {
            shape: genos_scene::Shape::Square,
            position: Vec3::new(0.0, 0.0, -0.65),
            size: 0.2,
            height: 1.2,
            color: [1.0, 1.0, 1.0],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let scene = room(vec![lamp], vec![wall.clone()], vec![post]);
        let floor = radiance(&scene, [0.0, 0.0, -0.3], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
        let direct = direct_light(&scene, [0.0, 0.02, -0.3], [0.0, 1.0, 0.0]);
        assert!(luminance(direct) < 1.0e-4, "direct leaks {direct:?}");
        assert!(luminance(floor) > 0.01, "no bounce {floor:?}");
        // Behind the wall nothing lit is in sight within one bounce.
        let lone = room(scene.lights_cloned(), vec![wall], Vec::new());
        let behind = radiance(&lone, [0.0, 0.0, 1.5], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
        assert!(
            luminance(behind) < 1.0e-3,
            "light leaks through the wall {behind:?}"
        );
    }

    #[test]
    fn a_ray_meets_a_face_whose_normal_faces_it() {
        for (dir, want) in [
            ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]),
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ] {
            let origin = [-dir[0] * 3.0, 1.0, -dir[2] * 3.0];
            let (_, n) = hit_box(origin, dir, [-1.0, 0.0, -1.0], [1.0, 2.0, 1.0], 10.0).unwrap();
            assert_eq!(n, want, "ray {dir:?}");
        }
    }

    #[test]
    fn a_dark_reference_rejects_a_lit_picture() {
        assert_eq!(agreement(0.1, 0.01), 0.0);
        assert!(agreement(0.10, 0.10) > 0.99);
    }

    #[test]
    fn the_tone_curve_undoes_below_the_bend() {
        assert!((linear_from_display(0.25) - 0.25).abs() < 1.0e-5);
    }

    fn penumbra_scene(wall: bool) -> Scene {
        let lamp = Light {
            position: Vec3::new(0.0, 3.0, 0.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        };
        let walls = if wall {
            vec![Wall {
                position: Vec3::new(0.0, 0.0, 1.0),
                half_x: 2.0,
                half_z: 0.05,
                height: 1.5,
                base: 0.0,
                color: [1.0, 1.0, 1.0],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            }]
        } else {
            Vec::new()
        };
        room(vec![lamp], walls, Vec::new())
    }

    #[test]
    fn an_open_disc_matches_the_centre_and_a_covered_disc_is_dark() {
        let open = penumbra_scene(false);
        let origin = [0.0, 0.02, 0.4];
        let normal = [0.0, 1.0, 0.0];
        let lit = direct_light(&open, origin, normal);
        let toward = [0.0, 3.0 - origin[1], -origin[2]];
        let dist = (toward[0] * toward[0] + toward[1] * toward[1] + toward[2] * toward[2]).sqrt();
        let nd = toward[1] / dist;
        let dist2 = dist * dist;
        let centre = nd * 72.0 / dist2.max(0.1 * 0.1);
        assert!(
            (lit[0] - centre).abs() < 1.0e-3,
            "open disc {lit:?} centre {centre}"
        );
        let blocked = penumbra_scene(true);
        let shadow = direct_light_samples(&blocked, [0.0, 0.02, 1.4], normal, 64);
        assert!(
            luminance(shadow) < 1.0e-4,
            "the wall does not cover the disc {shadow:?}"
        );
        let clear = direct_light_samples(&blocked, [0.0, 0.02, 3.2], normal, 64);
        let open_far = direct_light_samples(&open, [0.0, 0.02, 3.2], normal, 64);
        assert!(
            (clear[0] - open_far[0]).abs() < 1.0e-3,
            "a point past the graze is not fully lit: blocked {clear:?} open {open_far:?}"
        );
    }

    #[test]
    fn a_wall_opens_a_disc_penumbra() {
        let scene = penumbra_scene(true);
        let normal = [0.0, 1.0, 0.0];
        let mut lo = None;
        let mut hi = None;
        let mut mid = 0u32;
        let mut prev = 0.0;
        for step in 0..40 {
            let z = 1.6 + step as f32 * 0.03;
            let y = luminance(direct_light_samples(&scene, [0.0, 0.02, z], normal, 64));
            let open = luminance(direct_light_samples(
                &penumbra_scene(false),
                [0.0, 0.02, z],
                normal,
                16,
            ));
            let vis = if open > 1.0e-6 { y / open } else { 0.0 };
            if vis > 0.2 && vis < 0.8 {
                mid += 1;
            }
            if lo.is_none() && vis >= 0.2 {
                lo = Some(z);
            }
            if hi.is_none() && vis >= 0.8 {
                hi = Some(z);
            }
            if step > 0 {
                assert!(
                    vis + 0.08 >= prev,
                    "the penumbra steps backward at z {z}: {vis} after {prev}"
                );
            }
            prev = vis;
        }
        assert!(
            lo.is_some() && hi.is_some(),
            "the profile never crosses 0.2 and 0.8: lo {lo:?} hi {hi:?}"
        );
        let lo = lo.unwrap();
        let hi = hi.unwrap();
        let width = hi - lo;
        assert!(
            width > 0.06 && width < 0.40,
            "penumbra width {width} m (z {lo}..{hi}), expected the 0.1 m disc"
        );
        assert!(mid >= 2, "the profile has no partial samples ({mid})");
        let direct = include_str!("../shaders/lighting_direct.comp");
        let rays = include_str!("../shaders/scene_rays.glsl");
        assert!(
            direct.contains("const float SUN_DISC = 0.00465047;"),
            "the shader sun disc drifted from {SUN_DISC}"
        );
        assert!(
            rays.contains("const float LAMP_RADIUS = 0.1;"),
            "the shader lamp radius drifted"
        );
    }
}
