//! The picture a gizmo is picked against.
//!
//! The basis matches `genos_scene::view_proj`: Y is up, the eye looks along
//! `forward`, and picture pixel `(0, 0)` is the top left. A perspective
//! picture uses the same half-angle tangent as `Camera.view_tan`. A parallel
//! picture uses `Camera.parallel_half`.

use genos_math::Vec3;

use crate::narrow::f32_from_u32;

/// A ray in world space. `direction` is not unit length.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

/// One frame of the picture. The gizmo crate does not open a window.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub eye: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub width: f32,
    pub height: f32,
    /// Tangent of half the vertical field. Zero selects the parallel picture.
    pub view_tan: f32,
    /// Half the picture height in metres when [`Self::view_tan`] is zero.
    pub parallel_half: f32,
}

/// A pixel. The origin is the top left of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pixel {
    pub x: f32,
    pub y: f32,
}

impl Pixel {
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        Self::new(self.x - other.x, self.y - other.y).length()
    }
}

impl Picture {
    /// A perspective or parallel picture aimed along `forward`.
    ///
    /// `view_tan` is the camera's half-angle tangent. `parallel_half` above
    /// zero, with `view_tan` at zero, is the parallel picture.
    #[must_use]
    pub fn looking(
        eye: Vec3,
        forward: Vec3,
        width: f32,
        height: f32,
        view_tan: f32,
        parallel_half: f32,
    ) -> Self {
        let (forward, right, up) = basis(forward);
        let width = if width.is_finite() && width >= 1.0 {
            width
        } else {
            1.0
        };
        let height = if height.is_finite() && height >= 1.0 {
            height
        } else {
            1.0
        };
        let parallel = parallel_half.is_finite() && parallel_half > 0.0 && view_tan == 0.0;
        let view_tan = if parallel {
            0.0
        } else if view_tan.is_finite() && view_tan > 1.0e-4 {
            view_tan
        } else {
            crate::DEFAULT_VIEW_TAN
        };
        Self {
            eye,
            forward,
            right,
            up,
            width,
            height,
            view_tan,
            parallel_half: if parallel { parallel_half } else { 0.0 },
        }
    }

    /// Named poses the debug binary and the tests share.
    #[must_use]
    pub fn preset(name: &str, width: u32, height: u32) -> Option<Self> {
        let width = f32_from_u32(width);
        let height = f32_from_u32(height);
        let (eye, target) = match name {
            "front" => (Vec3::new(0.0, 1.7, 6.0), Vec3::new(0.0, 1.0, 0.0)),
            "above" => (Vec3::new(0.0, 8.0, 0.01), Vec3::ZERO),
            "corner" => (Vec3::new(4.0, 3.0, 4.0), Vec3::ZERO),
            _ => return None,
        };
        Some(Self::looking(
            eye,
            target - eye,
            width,
            height,
            crate::DEFAULT_VIEW_TAN,
            0.0,
        ))
    }

    #[must_use]
    pub fn parallel(self) -> bool {
        self.parallel_half > 0.0
    }

    /// World metres per picture pixel at `depth` metres in front of the eye.
    #[must_use]
    pub fn world_per_pixel(self, depth: f32) -> f32 {
        let depth = if depth.is_finite() && depth > 0.05 {
            depth
        } else {
            0.05
        };
        if self.parallel() {
            return (2.0 * self.parallel_half) / self.height;
        }
        (2.0 * self.view_tan * depth) / self.height
    }

    /// Depth of `world` along the view. Negative is behind the eye.
    #[must_use]
    pub fn depth(self, world: Vec3) -> f32 {
        (world - self.eye).dot(self.forward)
    }

    /// Picture pixels of a world point. `None` when it is behind the eye.
    #[must_use]
    pub fn project(self, world: Vec3) -> Option<Pixel> {
        let depth = self.depth(world);
        if depth <= 1.0e-4 {
            return None;
        }
        let offset = world - self.eye;
        let view_x = offset.dot(self.right);
        let view_y = offset.dot(self.up);
        let (ndc_x, ndc_y) = if self.parallel() {
            let half = self.parallel_half;
            let aspect = self.width / self.height;
            (view_x / (half * aspect), -view_y / half)
        } else {
            let aspect = self.width / self.height;
            (
                view_x / (depth * self.view_tan * aspect),
                -view_y / (depth * self.view_tan),
            )
        };
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            return None;
        }
        Some(Pixel::new(
            f32::midpoint(ndc_x, 1.0) * self.width,
            f32::midpoint(ndc_y, 1.0) * self.height,
        ))
    }

    /// The ray through one pixel. The origin is the eye, including a parallel picture.
    #[must_use]
    pub fn ray(self, pixel: Pixel) -> Ray {
        let ndc_x = (pixel.x / self.width) * 2.0 - 1.0;
        let ndc_y = (pixel.y / self.height) * 2.0 - 1.0;
        let aspect = self.width / self.height;
        if self.parallel() {
            let half = self.parallel_half;
            let origin =
                self.eye + self.right * (ndc_x * half * aspect) + self.up * (-ndc_y * half);
            return Ray {
                origin,
                direction: self.forward,
            };
        }
        let direction = self.right * (ndc_x * self.view_tan * aspect)
            + self.up * (-ndc_y * self.view_tan)
            + self.forward;
        Ray {
            origin: self.eye,
            direction,
        }
    }
}

fn basis(forward: Vec3) -> (Vec3, Vec3, Vec3) {
    let mut forward = forward.normalize();
    if forward.length_squared() < 1.0e-8 {
        forward = Vec3::new(0.0, 0.0, -1.0);
    }
    let mut right = forward.cross(Vec3::Y);
    if right.length_squared() < 1.0e-8 {
        right = forward.cross(Vec3::Z);
    }
    let right = right.normalize();
    let up = right.cross(forward);
    (forward, right, up)
}

#[cfg(test)]
mod tests {
    use super::{Picture, Pixel};
    use genos_math::Vec3;

    fn front() -> Picture {
        Picture::looking(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.0, -1.0),
            200.0,
            100.0,
            1.0,
            0.0,
        )
    }

    #[test]
    fn a_point_to_the_right_lands_right_of_centre_and_up_lands_above() {
        let picture = front();
        let right = picture.project(Vec3::new(1.0, 0.0, 0.0)).expect("right");
        let up = picture.project(Vec3::new(0.0, 1.0, 0.0)).expect("up");
        assert!(right.x > 100.0);
        assert!(up.y < 50.0);
    }

    #[test]
    fn the_centre_ray_looks_forward_and_a_projected_point_round_trips() {
        let picture = front();
        let ray = picture.ray(Pixel::new(100.0, 50.0));
        let direction = ray.direction.normalize();
        assert!(direction.dot(picture.forward) > 0.99);
        let world = Vec3::new(1.0, 0.0, 0.0);
        let pixel = picture.project(world).expect("pixel");
        let back = picture.ray(pixel);
        let depth = picture.depth(world);
        let hit = back.origin
            + back.direction.normalize()
                * (depth / back.direction.normalize().dot(picture.forward));
        let gap = (hit - world).length();
        assert!(gap < 1.0e-3, "{gap}");
    }

    #[test]
    fn a_point_behind_the_eye_is_not_on_the_picture() {
        let picture = front();
        assert!(picture.project(Vec3::new(0.0, 0.0, 6.0)).is_none());
    }
}
