//! The transform gizmo and the vision-cone gizmo.
//!
//! Registration is by component key. The interaction core never matches
//! these names. A later component calls [`Registry::register`] with its own
//! type.

use genos_math::{Quat, Vec3};

use crate::model::{
    paint, perpendicular, unit, Constraint, GizmoDesc, Handle, Mode, Primitive, ScalarMeasure,
    SubjectView,
};

pub const POSE_KEY: &str = "pose";
/// A subject that carries this turns about +Y only: the renderer draws a
/// solid, a wall, or a lamp's yaw and no tilt, so only that ring is offered.
pub const YAW_ONLY_KEY: &str = "pose.yaw_only";
pub const VISION_KEY: &str = "vision";

const AXIS_X: [f32; 3] = [0.90, 0.22, 0.18];
const AXIS_Y: [f32; 3] = [0.25, 0.78, 0.28];
const AXIS_Z: [f32; 3] = [0.28, 0.46, 0.92];
const VISION: [f32; 3] = [0.95, 0.78, 0.25];

/// A component opts in by implementing this and registering it.
pub trait GizmoSource: Send + Sync {
    fn component_key(&self) -> &'static str;
    fn describe(&self, subject: &SubjectView<'_>) -> Option<GizmoDesc>;
}

/// Registrations in insertion order. Two keys may not both be live; a second
/// registration of the same key replaces the first.
#[derive(Default)]
pub struct Registry {
    sources: Vec<Box<dyn GizmoSource>>,
}

impl Registry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
        }
    }

    pub fn register(&mut self, source: impl GizmoSource + 'static) {
        let key = source.component_key();
        self.sources.retain(|item| item.component_key() != key);
        self.sources.push(Box::new(source));
    }

    #[must_use]
    pub fn describe(&self, subject: &SubjectView<'_>) -> Vec<GizmoDesc> {
        let mut out = Vec::new();
        for source in &self.sources {
            if !subject.has_component(source.component_key()) {
                continue;
            }
            if let Some(desc) = source.describe(subject) {
                out.push(desc);
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PoseGizmo;

impl GizmoSource for PoseGizmo {
    fn component_key(&self) -> &'static str {
        POSE_KEY
    }

    #[expect(clippy::too_many_lines, reason = "the three modes are one match")]
    fn describe(&self, subject: &SubjectView<'_>) -> Option<GizmoDesc> {
        let length = subject.handle_length();
        let origin = subject.translation;
        let (axis_x, axis_y, axis_z) = basis(subject.rotation);
        let mut primitives = Vec::new();
        let mut handles = Vec::new();
        match subject.mode {
            Mode::Translate => {
                arrow_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_x,
                    length,
                    "translate.x",
                    AXIS_X,
                );
                arrow_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_y,
                    length,
                    "translate.y",
                    AXIS_Y,
                );
                arrow_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_z,
                    length,
                    "translate.z",
                    AXIS_Z,
                );
                plane_handle(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_x,
                    axis_y,
                    length,
                    "translate.xy",
                );
                plane_handle(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_y,
                    axis_z,
                    length,
                    "translate.yz",
                );
                plane_handle(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_z,
                    axis_x,
                    length,
                    "translate.zx",
                );
            }
            Mode::Rotate => {
                if !subject.has_component(YAW_ONLY_KEY) {
                    ring(
                        &mut primitives,
                        &mut handles,
                        subject,
                        origin,
                        axis_x,
                        length,
                        "rotate.x",
                        AXIS_X,
                    );
                }
                ring(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_y,
                    length,
                    "rotate.y",
                    AXIS_Y,
                );
                if !subject.has_component(YAW_ONLY_KEY) {
                    ring(
                        &mut primitives,
                        &mut handles,
                        subject,
                        origin,
                        axis_z,
                        length,
                        "rotate.z",
                        AXIS_Z,
                    );
                }
            }
            Mode::Scale => {
                scale_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_x,
                    length,
                    "scale.x",
                    AXIS_X,
                );
                scale_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_y,
                    length,
                    "scale.y",
                    AXIS_Y,
                );
                scale_axis(
                    &mut primitives,
                    &mut handles,
                    subject,
                    origin,
                    axis_z,
                    length,
                    "scale.z",
                    AXIS_Z,
                );
                let hot = subject.hovered == Some("scale.uniform");
                primitives.push(Primitive::Billboard {
                    center: origin,
                    size_px: 14.0,
                    color: paint([0.92, 0.92, 0.92], hot),
                });
                handles.push(Handle {
                    name: "scale.uniform".into(),
                    constraint: Constraint::UniformScale { origin },
                    grab: origin,
                });
            }
        }
        Some(GizmoDesc {
            component: POSE_KEY,
            primitives,
            handles,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VisionGizmo;

impl GizmoSource for VisionGizmo {
    fn component_key(&self) -> &'static str {
        VISION_KEY
    }

    fn describe(&self, subject: &SubjectView<'_>) -> Option<GizmoDesc> {
        let range = subject.scalar("range")?;
        let angle_deg = subject.scalar("angle_deg")?;
        if !range.is_finite() || !angle_deg.is_finite() {
            return None;
        }
        let range = range.max(0.05);
        let angle = angle_deg.clamp(1.0, 89.0).to_radians();
        let forward = unit(subject.rotation.rotate(Vec3::new(0.0, 0.0, -1.0)));
        let side = perpendicular(forward);
        let apex = subject.translation;
        let tip = apex + forward * range;
        let rim = apex + (forward * angle.cos() + side * angle.sin()) * range;
        let hot_range = subject.hovered == Some("vision.range");
        let hot_angle = subject.hovered == Some("vision.angle");
        let color = paint(VISION, hot_range || hot_angle);
        let mut primitives = vec![
            Primitive::Cone {
                apex,
                axis: forward,
                angle,
                range,
                segments: 16,
                color,
            },
            Primitive::Arrow {
                origin: apex,
                direction: forward,
                length: range,
                color: paint(VISION, hot_range),
            },
        ];
        primitives.push(Primitive::Disc {
            center: rim,
            normal: forward,
            radius: subject.handle_length() * 0.08,
            segments: 8,
            filled: true,
            color: paint([1.0, 0.95, 0.55], hot_angle),
        });
        let handles = vec![
            Handle {
                name: "vision.range".into(),
                constraint: Constraint::Scalar {
                    name: "range".into(),
                    origin: apex,
                    direction: forward,
                    secondary: side,
                    measure: ScalarMeasure::Along,
                },
                grab: tip,
            },
            Handle {
                name: "vision.angle".into(),
                constraint: Constraint::Scalar {
                    name: "angle_deg".into(),
                    origin: apex,
                    direction: forward,
                    secondary: side,
                    measure: ScalarMeasure::Angle,
                },
                grab: rim,
            },
        ];
        Some(GizmoDesc {
            component: VISION_KEY,
            primitives,
            handles,
        })
    }
}

fn basis(rotation: Quat) -> (Vec3, Vec3, Vec3) {
    (
        unit(rotation.rotate(Vec3::X)),
        unit(rotation.rotate(Vec3::Y)),
        unit(rotation.rotate(Vec3::Z)),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one arrow field"
)]
fn arrow_axis(
    primitives: &mut Vec<Primitive>,
    handles: &mut Vec<Handle>,
    subject: &SubjectView<'_>,
    origin: Vec3,
    direction: Vec3,
    length: f32,
    name: &str,
    color: [f32; 3],
) {
    let hot = subject.hovered == Some(name);
    primitives.push(Primitive::Arrow {
        origin,
        direction,
        length,
        color: paint(color, hot),
    });
    handles.push(Handle {
        name: name.into(),
        constraint: Constraint::Axis {
            origin,
            direction,
            length,
        },
        grab: origin + direction * length,
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one scale arrow field"
)]
fn scale_axis(
    primitives: &mut Vec<Primitive>,
    handles: &mut Vec<Handle>,
    subject: &SubjectView<'_>,
    origin: Vec3,
    direction: Vec3,
    length: f32,
    name: &str,
    color: [f32; 3],
) {
    let hot = subject.hovered == Some(name);
    primitives.push(Primitive::Arrow {
        origin,
        direction,
        length,
        color: paint(color, hot),
    });
    handles.push(Handle {
        name: name.into(),
        constraint: Constraint::AxisScale {
            origin,
            direction,
            length,
        },
        grab: origin + direction * length,
    });
    let tip = origin + direction * length;
    let half = length * 0.08;
    primitives.push(Primitive::Box {
        center: tip,
        rotation: subject.rotation,
        half: Vec3::new(half, half, half),
        color: paint(color, subject.hovered == Some(name)),
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one plane handle field"
)]
fn plane_handle(
    primitives: &mut Vec<Primitive>,
    handles: &mut Vec<Handle>,
    subject: &SubjectView<'_>,
    origin: Vec3,
    tangent: Vec3,
    bitangent: Vec3,
    length: f32,
    name: &str,
) {
    let size = length * 0.28;
    let a = origin + tangent * size * 0.35;
    let b = a + tangent * size;
    let c = b + bitangent * size;
    let d = a + bitangent * size;
    let color = paint([0.85, 0.85, 0.45], subject.hovered == Some(name));
    primitives.push(Primitive::Line { a, b, color });
    primitives.push(Primitive::Line { a: b, b: c, color });
    primitives.push(Primitive::Line { a: c, b: d, color });
    primitives.push(Primitive::Line { a: d, b: a, color });
    let normal = unit(tangent.cross(bitangent));
    handles.push(Handle {
        name: name.into(),
        constraint: Constraint::Plane {
            origin: a,
            normal,
            tangent,
            bitangent,
            size,
        },
        grab: a + tangent * size * 0.5 + bitangent * size * 0.5,
    });
}

#[expect(clippy::too_many_arguments, reason = "each argument is one ring field")]
fn ring(
    primitives: &mut Vec<Primitive>,
    handles: &mut Vec<Handle>,
    subject: &SubjectView<'_>,
    origin: Vec3,
    axis: Vec3,
    radius: f32,
    name: &str,
    color: [f32; 3],
) {
    primitives.push(Primitive::Arc {
        center: origin,
        axis,
        start: perpendicular(axis),
        sweep: std::f32::consts::TAU,
        radius,
        segments: 48,
        color: paint(color, subject.hovered == Some(name)),
    });
    // A 45° point in the ring plane, so the grab is not on another ring's axis.
    let along = perpendicular(axis);
    let across = unit(axis).cross(along);
    let grab_dir = unit(along + across);
    handles.push(Handle {
        name: name.into(),
        constraint: Constraint::Ring {
            origin,
            axis,
            radius,
        },
        grab: origin + grab_dir * radius,
    });
}

/// Local forward is -Z, matching the camera at yaw 0.
#[must_use]
pub fn scene_forward(rotation: Quat) -> Vec3 {
    unit(rotation.rotate(Vec3::new(0.0, 0.0, -1.0)))
}

/// Yaw about +Y in radians, the value `local_yaw` and `world_yaw` read.
///
/// This is the angle passed to [`Quat::from_axis_angle`](genos_math::Quat::from_axis_angle)
/// about +Y. Yaw 0 aims local -Z along world -Z. Positive yaw turns local +X
/// toward -Z, so local -Z turns toward -X. That is the scene solid, not the
/// camera's `look_direction`, whose positive yaw aims toward +X.
#[must_use]
pub fn scene_yaw_radians(rotation: Quat) -> f32 {
    let forward = scene_forward(rotation);
    (-forward.x).atan2(-forward.z)
}

#[must_use]
pub fn rotation_from_scene_yaw(yaw_radians: f32) -> Quat {
    Quat::from_axis_angle(Vec3::Y, yaw_radians)
}

/// The pose a host writes with `Scene::move_object`, `set_rotation`, and
/// `set_scale`. `set_local` takes the same three fields as one local transform.
///
/// `yaw_radians` is what `local_yaw` reads back from `rotation`.
#[derive(Clone, Copy, Debug)]
pub struct ScenePoseWrite {
    pub translation: Vec3,
    pub yaw_radians: f32,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[must_use]
pub fn scene_pose_write(translation: Vec3, rotation: Quat, scale: Vec3) -> ScenePoseWrite {
    ScenePoseWrite {
        translation,
        yaw_radians: scene_yaw_radians(rotation),
        rotation,
        scale,
    }
}

/// Hamilton product. `quat_mul(delta, old)` applies `old` first.
#[must_use]
pub fn quat_mul(left: Quat, right: Quat) -> Quat {
    Quat::new(
        left.w * right.x + left.x * right.w + left.y * right.z - left.z * right.y,
        left.w * right.y - left.x * right.z + left.y * right.w + left.z * right.x,
        left.w * right.z + left.x * right.y - left.y * right.x + left.z * right.w,
        left.w * right.w - left.x * right.x - left.y * right.y - left.z * right.z,
    )
}

#[cfg(test)]
mod tests {
    use super::{quat_mul, rotation_from_scene_yaw, scene_forward, scene_yaw_radians};
    use genos_math::{Quat, Vec3};

    #[test]
    fn scene_yaw_round_trips_and_positive_yaw_aims_toward_minus_x() {
        for yaw in [-1.2_f32, -0.8, -0.4, 0.0, 0.4, 0.8, 1.2] {
            let rotation = rotation_from_scene_yaw(yaw);
            let back = scene_yaw_radians(rotation);
            assert!((back - yaw).abs() < 1.0e-5, "{yaw} -> {back}");
        }
        let quarter = rotation_from_scene_yaw(std::f32::consts::FRAC_PI_2);
        let forward = scene_forward(quarter);
        assert!(forward.x < -0.9, "{forward:?}");
        assert!(forward.z.abs() < 1.0e-4, "{forward:?}");
    }

    #[test]
    fn a_world_yaw_applies_after_the_stored_rotation() {
        let old = Quat::IDENTITY;
        let delta = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2);
        let combined = quat_mul(delta, old).normalize();
        let error = (scene_yaw_radians(combined) - std::f32::consts::FRAC_PI_2).abs();
        assert!(error < 1.0e-4, "{error}");
    }
}
