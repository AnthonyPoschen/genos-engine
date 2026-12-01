//! What a gizmo declares: primitives and handles.
//!
//! A handle carries one constraint. The interaction core projects a drag
//! onto that constraint and does not know which component registered it.

use genos_math::{Quat, Vec3};

/// The translate, rotate, and scale cycle. A component gizmo ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Translate,
    Rotate,
    Scale,
}

impl Mode {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Translate => "translate",
            Self::Rotate => "rotate",
            Self::Scale => "scale",
        }
    }

    #[must_use]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Translate => Self::Rotate,
            Self::Rotate => Self::Scale,
            Self::Scale => Self::Translate,
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "translate" => Some(Self::Translate),
            "rotate" => Some(Self::Rotate),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }
}

/// How a scalar handle reads the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarMeasure {
    /// Metres added along the handle direction.
    Along,
    /// Degrees between the handle direction and the hit, from 1 to 89.
    Angle,
}

/// The constraint a drag is projected onto.
#[derive(Clone, Debug)]
pub enum Constraint {
    Axis {
        origin: Vec3,
        direction: Vec3,
        length: f32,
    },
    /// Scale along one axis. The grab point's parameter over the press
    /// parameter is the factor applied to that scale component.
    AxisScale {
        origin: Vec3,
        direction: Vec3,
        length: f32,
    },
    Plane {
        origin: Vec3,
        normal: Vec3,
        tangent: Vec3,
        bitangent: Vec3,
        size: f32,
    },
    Ring {
        origin: Vec3,
        axis: Vec3,
        radius: f32,
    },
    UniformScale {
        origin: Vec3,
    },
    Scalar {
        name: String,
        origin: Vec3,
        direction: Vec3,
        /// A unit direction in the angle plane, perpendicular to `direction`.
        secondary: Vec3,
        measure: ScalarMeasure,
    },
}

impl Constraint {
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Axis { .. } => "axis",
            Self::AxisScale { .. } => "axis_scale",
            Self::Plane { .. } => "plane",
            Self::Ring { .. } => "ring",
            Self::UniformScale { .. } => "uniform_scale",
            Self::Scalar { .. } => "scalar",
        }
    }

    #[must_use]
    pub fn origin(&self) -> Vec3 {
        match self {
            Self::Axis { origin, .. }
            | Self::AxisScale { origin, .. }
            | Self::Plane { origin, .. }
            | Self::Ring { origin, .. }
            | Self::UniformScale { origin }
            | Self::Scalar { origin, .. } => *origin,
        }
    }
}

/// One draggable part of a gizmo.
#[derive(Clone, Debug)]
pub struct Handle {
    pub name: String,
    pub constraint: Constraint,
    /// World point the pointer grabs.
    pub grab: Vec3,
}

/// A line, arc, cone, disc, arrow, box, or billboard in world space.
#[derive(Clone, Debug)]
pub enum Primitive {
    Line {
        a: Vec3,
        b: Vec3,
        color: [f32; 3],
    },
    Arc {
        center: Vec3,
        axis: Vec3,
        start: Vec3,
        sweep: f32,
        radius: f32,
        segments: u32,
        color: [f32; 3],
    },
    Cone {
        apex: Vec3,
        axis: Vec3,
        angle: f32,
        range: f32,
        segments: u32,
        color: [f32; 3],
    },
    Disc {
        center: Vec3,
        normal: Vec3,
        radius: f32,
        segments: u32,
        filled: bool,
        color: [f32; 3],
    },
    Arrow {
        origin: Vec3,
        direction: Vec3,
        length: f32,
        color: [f32; 3],
    },
    Box {
        center: Vec3,
        rotation: Quat,
        half: Vec3,
        color: [f32; 3],
    },
    Billboard {
        center: Vec3,
        size_px: f32,
        color: [f32; 3],
    },
}

/// The visuals and handles one registration produced for one subject.
#[derive(Clone, Debug)]
pub struct GizmoDesc {
    pub component: &'static str,
    pub primitives: Vec<Primitive>,
    pub handles: Vec<Handle>,
}

/// What the widget builders read. The session fills it. A widget does not
/// reach into the scene.
#[derive(Clone, Debug)]
pub struct SubjectView<'a> {
    pub index: u32,
    pub generation: u32,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub components: &'a [String],
    pub scalars: &'a [(String, f32)],
    pub mode: Mode,
    pub hovered: Option<&'a str>,
    /// World metres per pixel at this subject, from the constant screen size.
    pub world_per_pixel: f32,
    pub handle_px: f32,
}

impl SubjectView<'_> {
    #[must_use]
    pub fn has_component(&self, key: &str) -> bool {
        self.components.iter().any(|name| name == key)
    }

    #[must_use]
    pub fn scalar(&self, name: &str) -> Option<f32> {
        self.scalars
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| *value)
    }

    #[must_use]
    pub fn handle_length(&self) -> f32 {
        (self.handle_px * self.world_per_pixel).max(1.0e-4)
    }
}

#[must_use]
pub fn paint(color: [f32; 3], hot: bool) -> [f32; 3] {
    if !hot {
        return color;
    }
    [
        color[0] * 0.35 + 0.65,
        color[1] * 0.35 + 0.65,
        color[2] * 0.35 + 0.65,
    ]
}

#[must_use]
pub fn unit(direction: Vec3) -> Vec3 {
    let normal = direction.normalize();
    if normal.length_squared() < 1.0e-8 {
        Vec3::X
    } else {
        normal
    }
}

/// A unit vector perpendicular to `axis`.
#[must_use]
pub fn perpendicular(axis: Vec3) -> Vec3 {
    let side = axis.cross(Vec3::Y);
    if side.length_squared() < 1.0e-8 {
        unit(axis.cross(Vec3::X))
    } else {
        unit(side)
    }
}
