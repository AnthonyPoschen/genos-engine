//! Degree-valued swing and twist for the offline fitting solver.
use crate::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy)]
pub struct Axes {
    pub twist: Vec3,
    pub flex: Vec3,
    pub side: Vec3,
}
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
pub struct Turn {
    pub flex: f64,
    pub side: f64,
    pub twist: f64,
}
#[must_use]
pub fn axes_of(along: Vec3) -> Axes {
    let twist = if along.length() < 1e-12 {
        Vec3::Y
    } else {
        along.normalize()
    };
    let mut flex = Vec3::X - twist * twist.x;
    if flex.length_squared() < 1e-6 {
        flex = Vec3::Z.cross(twist);
    }
    flex = flex.normalize();
    Axes {
        twist,
        flex,
        side: flex.cross(twist),
    }
}
#[must_use]
pub fn rolled(axes: Axes, degrees: f64) -> Axes {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let flex = (axes.flex * cos + axes.side * sin).normalize();
    Axes {
        twist: axes.twist,
        flex,
        side: flex.cross(axes.twist),
    }
}
#[must_use]
pub fn qeuler(e: Vec3) -> Quat {
    Quat::from_euler(
        glam::EulerRot::ZYX,
        e.z.to_radians(),
        e.y.to_radians(),
        e.x.to_radians(),
    )
}
#[must_use]
pub fn euler_of_matrix(m: Mat3) -> Vec3 {
    Vec3::new(
        m.y_axis.z.atan2(m.z_axis.z),
        (-m.x_axis.z).clamp(-1., 1.).asin(),
        m.x_axis.y.atan2(m.x_axis.x),
    )
    .map(f64::to_degrees)
}
#[must_use]
pub fn compose(turn: Turn, axes: Axes) -> Quat {
    Quat::from_scaled_axis(axes.flex * turn.flex.to_radians() + axes.side * turn.side.to_radians())
        * Quat::from_axis_angle(axes.twist, turn.twist.to_radians())
}
#[must_use]
pub fn decompose(rotation: Quat, axes: Axes) -> Turn {
    let q = if rotation.w < 0. {
        -rotation.normalize()
    } else {
        rotation.normalize()
    };
    let along = q.xyz().dot(axes.twist);
    let twist = 2. * along.atan2(q.w);
    let swing = q * Quat::from_axis_angle(axes.twist, -twist);
    let rv = if swing.w < 0. { -swing } else { swing }.to_scaled_axis();
    Turn {
        flex: rv.dot(axes.flex).to_degrees(),
        side: rv.dot(axes.side).to_degrees(),
        twist: twist.to_degrees(),
    }
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Box,
    #[serde(rename = "cone", alias = "ellipse")]
    Ellipse,
}
#[derive(Clone, Copy, Deserialize)]
pub struct Limit {
    pub shape: Shape,
    pub flex: [f64; 2],
    pub side: [f64; 2],
    pub twist: [f64; 2],
    #[serde(default)]
    pub roll: f64,
}
fn fraction(angle: f64, bounds: [f64; 2]) -> f64 {
    let end = if angle >= 0. { bounds[1] } else { -bounds[0] };
    if angle == 0. {
        0.
    } else if end <= 0. {
        f64::INFINITY
    } else {
        angle / end
    }
}
impl Limit {
    #[must_use]
    pub fn clamp(self, t: Turn) -> Turn {
        let twist = t.twist.clamp(self.twist[0], self.twist[1]);
        match self.shape {
            Shape::Box => Turn {
                flex: t.flex.clamp(self.flex[0], self.flex[1]),
                side: t.side.clamp(self.side[0], self.side[1]),
                twist,
            },
            Shape::Ellipse => {
                let reach = fraction(t.flex, self.flex)
                    .hypot(fraction(t.side, self.side))
                    .max(1.);
                Turn {
                    flex: t.flex / reach,
                    side: t.side / reach,
                    twist,
                }
            }
        }
    }
    #[must_use]
    pub fn excess(self, t: Turn) -> f64 {
        let c = self.clamp(t);
        (t.flex - c.flex)
            .hypot(t.side - c.side)
            .max((t.twist - c.twist).abs())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rolled_axes_preserve_angles() {
        for dir in [Vec3::Y, Vec3::X, Vec3::new(0.1, -0.8, 0.4)] {
            let axes = rolled(axes_of(dir), -38.);
            let t = Turn {
                flex: 42.,
                side: -8.,
                twist: 35.,
            };
            let q = compose(t, axes);
            let a = decompose(q, axes);
            assert!(
                (a.flex - t.flex).abs() < 1e-10
                    && (a.side - t.side).abs() < 1e-10
                    && (a.twist - t.twist).abs() < 1e-10
            );
            assert!(qeuler(euler_of_matrix(Mat3::from_quat(q))).dot(q).abs() > 1. - 1e-10);
        }
    }
}
