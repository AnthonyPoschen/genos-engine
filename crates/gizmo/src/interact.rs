//! Picking and constraint projection.
//!
//! A hit has to pass a picture-pixel distance test and a ray test. A drag
//! then moves only along the handle's constraint. The facing plane of an
//! axis drag is fixed at the press, so a later pointer sample uses the same
//! plane.

use genos_math::Vec3;

use crate::model::{Constraint, Handle, ScalarMeasure};
use crate::picture::{Picture, Pixel, Ray};

const RING_SAMPLES: u32 = 48;

/// One handle under the pointer.
#[derive(Clone, Debug)]
pub struct Hit {
    pub name: String,
    pub depth: f32,
    pub screen_px: f32,
    pub ray_distance: f32,
}

/// Pick the nearest handle that passes both tests.
///
/// Rings under the pointer are ranked by picture-pixel distance, then depth,
/// then ray distance, then the handle name. Other handles keep depth first,
/// then picture pixels, then ray distance, then the name. The same picture
/// and the same handles always pick the same name.
#[must_use]
pub fn pick(handles: &[Handle], picture: Picture, pixel: Pixel, pick_px: f32) -> Option<Hit> {
    let mut best: Option<(Hit, bool)> = None;
    for handle in handles {
        let Some(hit) = test_handle(handle, picture, pixel, pick_px) else {
            continue;
        };
        let is_ring = matches!(handle.constraint, Constraint::Ring { .. });
        let replace = match &best {
            None => true,
            Some((current, current_ring)) => closer(&hit, is_ring, current, *current_ring),
        };
        if replace {
            best = Some((hit, is_ring));
        }
    }
    best.map(|(hit, _)| hit)
}

/// True when `a` is earlier than `b` by more than a pixel-sized slack.
fn earlier(a: f32, b: f32) -> Option<bool> {
    if a < b - 1.0e-4 {
        Some(true)
    } else if b < a - 1.0e-4 {
        Some(false)
    } else {
        None
    }
}

fn closer(hit: &Hit, hit_is_ring: bool, current: &Hit, current_is_ring: bool) -> bool {
    let by_name = || hit.name < current.name;
    if hit_is_ring && current_is_ring {
        earlier(hit.screen_px, current.screen_px)
            .or_else(|| earlier(hit.depth, current.depth))
            .or_else(|| earlier(hit.ray_distance, current.ray_distance))
            .unwrap_or_else(by_name)
    } else {
        earlier(hit.depth, current.depth)
            .or_else(|| earlier(hit.screen_px, current.screen_px))
            .or_else(|| earlier(hit.ray_distance, current.ray_distance))
            .unwrap_or_else(by_name)
    }
}

fn test_handle(handle: &Handle, picture: Picture, pixel: Pixel, pick_px: f32) -> Option<Hit> {
    let (screen_px, ray_distance, depth) = match &handle.constraint {
        Constraint::Axis { origin, .. } | Constraint::AxisScale { origin, .. } => {
            segment_tests(picture, pixel, *origin, handle.grab)?
        }
        Constraint::Plane {
            origin,
            normal,
            tangent,
            bitangent,
            size,
        } => plane_tests(
            picture, pixel, *origin, *normal, *tangent, *bitangent, *size,
        )?,
        Constraint::Ring {
            origin,
            axis,
            radius,
        } => ring_tests(picture, pixel, *origin, *axis, *radius)?,
        Constraint::UniformScale { origin } => point_tests(picture, pixel, *origin)?,
        Constraint::Scalar {
            origin, measure, ..
        } => match measure {
            ScalarMeasure::Along => segment_tests(picture, pixel, *origin, handle.grab)?,
            ScalarMeasure::Angle => point_tests(picture, pixel, handle.grab)?,
        },
    };
    let slack = pick_px * picture.world_per_pixel(depth);
    if screen_px > pick_px || ray_distance > slack.max(1.0e-4) {
        return None;
    }
    Some(Hit {
        name: handle.name.clone(),
        depth,
        screen_px,
        ray_distance,
    })
}

fn segment_tests(picture: Picture, pixel: Pixel, a: Vec3, b: Vec3) -> Option<(f32, f32, f32)> {
    let (screen_px, depth) = screen_segment(picture, pixel, a, b)?;
    let ray = picture.ray(pixel);
    let ray_distance = ray_segment_distance(ray, a, b);
    Some((screen_px, ray_distance, depth))
}

fn point_tests(picture: Picture, pixel: Pixel, point: Vec3) -> Option<(f32, f32, f32)> {
    let depth = picture.depth(point);
    if depth <= 1.0e-4 {
        return None;
    }
    let projected = picture.project(point)?;
    let ray = picture.ray(pixel);
    let ray_distance = ray_point_distance(ray, point);
    Some((pixel.distance(projected), ray_distance, depth))
}

fn plane_tests(
    picture: Picture,
    pixel: Pixel,
    origin: Vec3,
    normal: Vec3,
    tangent: Vec3,
    bitangent: Vec3,
    size: f32,
) -> Option<(f32, f32, f32)> {
    let ray = picture.ray(pixel);
    let hit = ray_plane(ray, origin, normal)?;
    let delta = hit - origin;
    let u = delta.dot(tangent.normalize());
    let v = delta.dot(bitangent.normalize());
    let inside = u >= -size * 0.05 && v >= -size * 0.05 && u <= size * 1.05 && v <= size * 1.05;
    if !inside {
        return None;
    }
    let depth = picture.depth(hit);
    if depth <= 1.0e-4 {
        return None;
    }
    let projected = picture.project(hit)?;
    Some((pixel.distance(projected), 0.0, depth))
}

fn ring_tests(
    picture: Picture,
    pixel: Pixel,
    origin: Vec3,
    axis: Vec3,
    radius: f32,
) -> Option<(f32, f32, f32)> {
    let axis = axis.normalize();
    let mut best_screen = f32::MAX;
    let mut best_point = None;
    let start = crate::model::perpendicular(axis) * radius;
    for step in 0..RING_SAMPLES {
        let turns = crate::narrow::f32_from_u32(step) / crate::narrow::f32_from_u32(RING_SAMPLES);
        let angle = turns * std::f32::consts::TAU;
        let point = origin + genos_math::Quat::from_axis_angle(axis, angle).rotate(start);
        let Some(projected) = picture.project(point) else {
            continue;
        };
        let distance = pixel.distance(projected);
        if distance < best_screen {
            best_screen = distance;
            best_point = Some(point);
        }
    }
    let point = best_point?;
    let depth = picture.depth(point);
    if depth <= 1.0e-4 {
        return None;
    }
    let ray = picture.ray(pixel);
    let ray_distance = match ray_plane(ray, origin, axis) {
        Some(hit) => {
            let planar = hit - origin;
            let radial = (planar - axis * planar.dot(axis)).length();
            (radial - radius).abs()
        }
        None => ray_point_distance(ray, point),
    };
    Some((best_screen, ray_distance, depth))
}

fn screen_segment(picture: Picture, pixel: Pixel, a: Vec3, b: Vec3) -> Option<(f32, f32)> {
    let pa = picture.project(a)?;
    let pb = picture.project(b)?;
    let distance = point_segment_distance(pixel, pa, pb);
    let depth = picture
        .depth(a)
        .min(picture.depth(b))
        .max(picture.depth(a + (b - a) * 0.5));
    Some((distance, depth))
}

fn point_segment_distance(point: Pixel, a: Pixel, b: Pixel) -> f32 {
    let ab_x = b.x - a.x;
    let ab_y = b.y - a.y;
    let length_sq = ab_x * ab_x + ab_y * ab_y;
    if length_sq <= 1.0e-8 {
        return point.distance(a);
    }
    let t = (((point.x - a.x) * ab_x + (point.y - a.y) * ab_y) / length_sq).clamp(0.0, 1.0);
    point.distance(Pixel::new(a.x + ab_x * t, a.y + ab_y * t))
}

/// The plane that contains `axis` and faces `view_dir` as squarely as it can.
#[must_use]
pub fn facing_normal(axis: Vec3, view_dir: Vec3) -> Vec3 {
    let axis = crate::model::unit(axis);
    let view = crate::model::unit(view_dir);
    let side = axis.cross(view);
    if side.length_squared() < 1.0e-8 {
        return crate::model::perpendicular(axis);
    }
    crate::model::unit(axis.cross(side))
}

#[must_use]
pub fn ray_plane(ray: Ray, point: Vec3, normal: Vec3) -> Option<Vec3> {
    let denom = normal.dot(ray.direction);
    if denom.abs() < 1.0e-8 {
        return None;
    }
    let t = normal.dot(point - ray.origin) / denom;
    if t < 0.0 || !t.is_finite() {
        return None;
    }
    let hit = ray.origin + ray.direction * t;
    if hit.x.is_finite() && hit.y.is_finite() && hit.z.is_finite() {
        Some(hit)
    } else {
        None
    }
}

/// Translation that moves from `start_s` to `end_s` along a unit axis.
///
/// The result is exactly parallel to `axis`. A hit that shares `start_s`
/// produces a zero vector even when it is far from the axis in the plane.
#[must_use]
pub fn axis_translation(axis: Vec3, start_s: f32, end_s: f32) -> Vec3 {
    crate::model::unit(axis) * (end_s - start_s)
}

#[must_use]
pub fn axis_parameter(hit: Vec3, origin: Vec3, axis: Vec3) -> f32 {
    (hit - origin).dot(crate::model::unit(axis))
}

/// Signed angle from `from` to `to` about `axis`, in radians.
#[must_use]
pub fn signed_angle(from: Vec3, to: Vec3, axis: Vec3) -> f32 {
    let axis = crate::model::unit(axis);
    let from = crate::model::unit(from - axis * from.dot(axis));
    let to = crate::model::unit(to - axis * to.dot(axis));
    let sin = axis.dot(from.cross(to));
    let cos = from.dot(to).clamp(-1.0, 1.0);
    sin.atan2(cos)
}

#[must_use]
pub fn snap_step(value: f32, step: f32) -> f32 {
    if !step.is_finite() || step <= 0.0 || !value.is_finite() {
        return value;
    }
    (value / step).round() * step
}

fn ray_point_distance(ray: Ray, point: Vec3) -> f32 {
    let direction = ray.direction.normalize();
    if direction.length_squared() < 1.0e-8 {
        return (point - ray.origin).length();
    }
    let offset = point - ray.origin;
    let t = offset.dot(direction).max(0.0);
    (offset - direction * t).length()
}

fn ray_segment_distance(ray: Ray, a: Vec3, b: Vec3) -> f32 {
    let direction = ray.direction.normalize();
    if direction.length_squared() < 1.0e-8 {
        return (a - ray.origin).length().min((b - ray.origin).length());
    }
    let segment = b - a;
    let w0 = ray.origin - a;
    let seg_seg = segment.dot(segment);
    let seg_ray = segment.dot(direction);
    let denom = seg_seg - seg_ray * seg_ray;
    let s = if denom.abs() < 1.0e-8 || seg_seg < 1.0e-8 {
        0.0
    } else {
        ((w0.dot(segment) - w0.dot(direction) * seg_ray) / denom).clamp(0.0, 1.0)
    };
    let t = (s * seg_ray - w0.dot(direction)).max(0.0);
    let on_ray = ray.origin + direction * t;
    let on_segment = a + segment * s;
    (on_ray - on_segment).length()
}

#[cfg(test)]
mod tests {
    use super::{axis_parameter, axis_translation, facing_normal, pick, ray_plane, signed_angle};
    use crate::model::{Constraint, Handle};
    use crate::picture::{Picture, Pixel};
    use genos_math::Vec3;

    fn picture() -> Picture {
        Picture::looking(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.0, -1.0),
            200.0,
            100.0,
            1.0,
            0.0,
        )
    }

    fn axis_x() -> Handle {
        Handle {
            name: "translate.x".into(),
            constraint: Constraint::Axis {
                origin: Vec3::ZERO,
                direction: Vec3::X,
                length: 1.0,
            },
            grab: Vec3::X,
        }
    }

    #[test]
    fn an_axis_drag_moves_only_along_the_axis() {
        let moved = axis_translation(Vec3::X, 0.0, 1.5);
        assert_eq!(moved.x, 1.5);
        assert_eq!(moved.y, 0.0);
        assert_eq!(moved.z, 0.0);
        let sideways = Vec3::new(1.0, 4.0, -2.0);
        let s = axis_parameter(sideways, Vec3::ZERO, Vec3::X);
        let constrained = axis_translation(Vec3::X, 0.0, s);
        assert_eq!(constrained.y, 0.0);
        assert_eq!(constrained.z, 0.0);
        assert_eq!(constrained.x, 1.0);
    }

    #[test]
    fn a_ring_from_plus_x_to_minus_z_is_a_positive_quarter_turn_about_y() {
        let angle = signed_angle(Vec3::X, Vec3::new(0.0, 0.0, -1.0), Vec3::Y);
        let error = (angle - std::f32::consts::FRAC_PI_2).abs();
        assert!(error < 1.0e-5, "{angle}");
    }

    #[test]
    fn the_pointer_on_the_x_axis_picks_that_handle_and_a_corner_misses() {
        let picture = picture();
        let handles = [
            axis_x(),
            Handle {
                name: "translate.y".into(),
                constraint: Constraint::Axis {
                    origin: Vec3::ZERO,
                    direction: Vec3::Y,
                    length: 1.0,
                },
                grab: Vec3::Y,
            },
        ];
        let on_x = picture.project(Vec3::new(0.6, 0.0, 0.0)).expect("project");
        let hit = pick(&handles, picture, on_x, 12.0).expect("hit");
        assert_eq!(hit.name, "translate.x");
        assert!(pick(&handles, picture, Pixel::new(2.0, 2.0), 8.0).is_none());
    }

    #[test]
    fn the_facing_plane_keeps_a_sideways_hit_on_the_same_axis_parameter() {
        let picture = picture();
        let ray = picture.ray(picture.project(Vec3::X).expect("end"));
        let normal = facing_normal(Vec3::X, ray.direction);
        let start = ray_plane(ray, Vec3::ZERO, normal).expect("start");
        let side_pixel = picture
            .project(Vec3::new(start.x, 1.0, start.z))
            .expect("side");
        let side_hit = ray_plane(picture.ray(side_pixel), Vec3::ZERO, normal).expect("side hit");
        let start_s = axis_parameter(start, Vec3::ZERO, Vec3::X);
        let side_s = axis_parameter(side_hit, Vec3::ZERO, Vec3::X);
        assert!((start_s - side_s).abs() < 1.0e-3, "{start_s} vs {side_s}");
        let delta = axis_translation(Vec3::X, start_s, side_s);
        assert_eq!(delta.y, 0.0);
        assert_eq!(delta.z, 0.0);
        assert!(delta.length() < 1.0e-3);
    }

    fn ring_handle(name: &str, axis: Vec3, radius: f32) -> Handle {
        let along = crate::model::perpendicular(axis);
        let across = crate::model::unit(axis).cross(along);
        let grab = crate::model::unit(along + across) * radius;
        Handle {
            name: name.into(),
            constraint: Constraint::Ring {
                origin: Vec3::ZERO,
                axis,
                radius,
            },
            grab,
        }
    }

    #[test]
    fn a_pointer_on_the_yaw_ring_picks_yaw_even_when_another_ring_is_nearer() {
        let picture = Picture::preset("corner", 1280, 720).expect("picture");
        let handles = [
            ring_handle("rotate.x", Vec3::X, 1.0),
            ring_handle("rotate.y", Vec3::Y, 1.0),
            ring_handle("rotate.z", Vec3::Z, 1.0),
        ];
        for (name, handle) in [
            ("rotate.x", &handles[0]),
            ("rotate.y", &handles[1]),
            ("rotate.z", &handles[2]),
        ] {
            let pixel = picture.project(handle.grab).expect("project");
            let hit = pick(&handles, picture, pixel, 10.0).expect("hit");
            assert_eq!(hit.name, name, "grab of {name} picked {}", hit.name);
        }
    }
}
