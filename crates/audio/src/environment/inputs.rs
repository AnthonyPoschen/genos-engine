//! All positions are local to the listener's physics origin, in metres.

use crate::{Barrier, Surface, Vec3};
use genos_math::f32_from_f64;
use genos_physics::{water::Water, Body, Shape, WidePos, World};

#[derive(Default, Clone, Copy, Debug)]
pub struct Environment {
    pub drive: Option<Drive>,
    pub tree: Option<Canopy>,
    pub boat: Option<Motorboat>,
    pub shore: Option<Shore>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnginePhase {
    /// Let the mixer time the switch, starter and catch for a preview.
    #[default]
    Automatic,
    Cranking,
    Running,
}

#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub phase: EnginePhase,
    pub engine: Vec3,
    pub forward: Vec3,
    /// Signed road speed along the forward axis.
    pub speed_mps: f32,
    /// Pedal opening in 0..=1. Braking and coasting close the pedal.
    pub throttle: f32,
    pub wind: Vec3,
    pub cab: bool,
    /// Supply shaft speed when the drivetrain has a tachometer.
    pub rpm: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Canopy {
    pub position: Vec3,
    pub wind_mps: f32,
    /// Crown deflection as a fraction of the bend limit.
    pub bend: f32,
}

fn wide(origin: WidePos, p: Vec3) -> WidePos {
    WidePos::new(
        origin.x + f64::from(p.x),
        origin.y + f64::from(p.y),
        origin.z + f64::from(p.z),
    )
}

#[derive(Clone, Copy, Debug)]
pub struct Shore {
    pub position: Vec3,
    pub current_mps: f32,
    pub rise_mps: f32,
}

impl Shore {
    /// Probe directly below the listener first. On land, look for banks
    /// in eight directions on three rings. Never put a source below the bed.
    #[must_use]
    pub fn near(water: &Water, origin: WidePos, seconds: f32, ear: Vec3) -> Option<Self> {
        if water.is_empty() {
            return None;
        }
        let sample = |p: Vec3| {
            let w = water.sample(wide(origin, p), seconds)?;
            if w.immersion > w.depth {
                return None;
            }
            let height = f32_from_f64(w.surface_y - origin.y);
            if (height - p.y).abs() > 24.0 {
                return None;
            }
            Some(Self {
                position: Vec3::new(p.x, height + 0.16, p.z),
                current_mps: w.velocity.x.hypot(w.velocity.z),
                rise_mps: w.velocity.y,
            })
        };
        sample(ear).or_else(|| {
            let diagonal = std::f32::consts::FRAC_1_SQRT_2;
            let a = (Vec3::X + Vec3::Z) * diagonal;
            let b = (Vec3::X - Vec3::Z) * diagonal;
            [2.0, 5.0, 12.0].into_iter().find_map(|r| {
                [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z, a, -a, b, -b]
                    .into_iter()
                    .find_map(|d| sample(ear + d * r))
            })
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Motorboat {
    pub engine: Vec3,
    pub propeller: Vec3,
    pub bow: Vec3,
    pub throttle: f32,
    pub wet: bool,
    pub through_water_mps: f32,
    pub impact_mps: f32,
}

impl Motorboat {
    /// Sample a box hull with its bow along local +X after buoyancy has stepped.
    #[must_use]
    pub fn sample(world: &World, hull: usize, throttle: f32) -> Option<Self> {
        let body = world.bodies.get(hull)?;
        let Shape::Box { half_extents: h } = body.shape else {
            return None;
        };
        let offset = |x, y| body.position + body.orientation.rotate(Vec3::new(x, y, 0.0));
        let water = world.water.sample(
            wide(world.origin, body.position),
            f32_from_f64(world.water_seconds),
        );
        let wet = world.water_load(hull).is_some_and(|l| l.wet_columns > 0);
        let relative = body.velocity - water.map_or(Vec3::ZERO, |w| w.velocity);
        let bow = offset(h.x + 0.1, 0.1);
        let motion = relative + body.angular_velocity.cross(bow - body.position);
        Some(Self {
            engine: offset(0.0, h.y + 0.6),
            propeller: offset(-h.x - 0.25, -h.y - 0.5),
            bow,
            throttle,
            wet,
            through_water_mps: relative.x.hypot(relative.z),
            impact_mps: (-motion.y).max(0.0),
        })
    }
}

/// Conservative projected bounds for the box hull in the boat trial.
#[must_use]
pub fn hull_surface(id: u32, body: &Body) -> Surface {
    let projected = |axis| {
        let v = body.orientation.rotate(axis);
        Vec3::new(v.x.abs(), v.y.abs(), v.z.abs())
    };
    let h = match body.shape {
        Shape::Box { half_extents } => half_extents,
        Shape::Sphere { .. } | Shape::Capsule { .. } | Shape::Plane { .. } | Shape::Mesh(_) => {
            Vec3::ZERO
        }
    };
    let half = projected(Vec3::X) * h.x + projected(Vec3::Y) * h.y + projected(Vec3::Z) * h.z;
    Surface {
        id,
        barrier: Barrier {
            min: body.position - half,
            max: body.position + half,
            absorption: 0.9,
        },
        cutoff_hz: 850.0,
        reflection: 0.55,
        reflection_hz: 4000.0,
    }
}

/// Bridge, thin panel and quay defaults for the water fixtures.
#[must_use]
pub fn wall_surface(id: u32, center: Vec3, half: Vec3) -> Surface {
    let (absorption, cutoff_hz, reflection, reflection_hz) = if half.x > 10.0 {
        (1.4, 600.0, 0.46, 3_000.0)
    } else if half.x < 0.2 {
        (3.8, 2_200.0, 0.8, 8_500.0)
    } else {
        (2.5, 1_050.0, 0.70, 7_000.0)
    };
    Surface {
        id,
        barrier: Barrier {
            min: center - half,
            max: center + half,
            absorption,
        },
        cutoff_hz,
        reflection,
        reflection_hz,
    }
}
