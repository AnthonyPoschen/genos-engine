//! Continuous contact between a vehicle's box and attached wood.
use super::{Segment, Tree};
use genos_math::{Mat4, Vec3};

/// Oriented hull in metres, with each orthogonal axis scaled by its half extent.
#[derive(Clone, Copy, Debug)]
pub struct SweepBox {
    pub center: Vec3,
    pub axes: [Vec3; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Impact {
    /// Fraction of the motion before the first touch.
    pub time: f32,
    /// World-space point on the surface of the wood.
    pub point: Vec3,
    /// Unit vector from the wood toward the box.
    pub normal: Vec3,
    pub segment: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Response {
    /// Reaction on the moving body, in N·s at the impact point.
    pub impulse: Vec3,
    pub broken: bool,
}

impl SweepBox {
    #[must_use]
    pub fn new(pose: Mat4, center: Vec3, half: Vec3) -> Self {
        Self {
            center: pose.transform_point(center),
            axes: [
                pose.transform_vector(Vec3::X * half.x),
                pose.transform_vector(Vec3::Y * half.y),
                pose.transform_vector(Vec3::Z * half.z),
            ],
        }
    }

    fn radius(self) -> f32 {
        self.axes
            .into_iter()
            .map(Vec3::length_squared)
            .sum::<f32>()
            .sqrt()
    }
}

impl Segment {
    /// Normal kinetic energy needed to shear the remaining section under
    /// broad contact, in joules. Point strikes use the local impulse instead.
    #[must_use]
    pub fn break_energy(&self) -> f32 {
        3_000_000.0 * self.radius * self.radius * (1.0 - self.damage)
    }
}

impl Tree {
    /// Earliest attached capsule touched during a short rigid motion. The
    /// caller may compare this against other obstacles before committing it.
    #[must_use]
    pub fn sweep(&self, start: SweepBox, end: SweepBox) -> Option<Impact> {
        self.sweep_where(start, end, |s| !s.detached && !s.is_stump())
    }

    /// Pedestrians can push past leaf sprays, but solid wood and stumps block them.
    #[must_use]
    pub fn sweep_walker(&self, start: SweepBox, end: SweepBox) -> Option<Impact> {
        self.sweep_where(start, end, |s| !s.leaf)
    }

    fn sweep_where(
        &self,
        start: SweepBox,
        end: SweepBox,
        solid: impl Fn(&Segment) -> bool,
    ) -> Option<Impact> {
        let delta = end.center - start.center;
        let reach = start.radius().max(end.radius()) + delta.length();
        // The longest root to leaf path, including its radius, is below 1.5 H.
        if (self.root - start.center).length_squared() > (1.5 * self.height + reach).powi(2) {
            return None;
        }
        self.segments
            .iter()
            .enumerate()
            .filter(|(_, s)| solid(s))
            .filter(|(_, s)| {
                (s.closest_point(start.center) - start.center).length_squared()
                    <= (s.radius + reach).powi(2)
            })
            .filter_map(|(index, s)| sweep_segment(start, end, *s, index))
            .min_by(|a, b| a.time.total_cmp(&b.time))
    }

    /// Resolve the selected hit with the world velocity at the contact and
    /// effective mass along the normal. Return the impulse to apply to the box.
    #[must_use]
    pub fn resolve(&mut self, impact: Impact, velocity: Vec3, mass: f32) -> Response {
        let Some(&s) = self.segments.get(impact.segment) else {
            return Response {
                impulse: Vec3::ZERO,
                broken: false,
            };
        };
        let speed = -velocity.dot(impact.normal);
        let energy = 0.5 * mass * speed * speed;
        if s.detached || s.is_stump() || speed <= 0.0 || !energy.is_finite() || energy <= 0.0 {
            return Response {
                impulse: Vec3::ZERO,
                broken: false,
            };
        }
        let work = s.break_energy();
        let broken = energy >= work;
        let impulse = if broken {
            // ½m(v²-u²) = work. Use the equivalent form 2W/(v+u)
            // so a thin branch still transfers momentum at high speed.
            let remaining = (speed * speed - 2.0 * work / mass).max(0.).sqrt();
            let impulse = impact.normal * (2.0 * work / (speed + remaining));
            self.sever(impact.segment, impact.point, -impulse);
            impulse
        } else {
            // A sustained throttle against a trunk is a support load. Let the
            // spring take the shock without accumulating damage every tick.
            self.bend(
                impact.segment,
                impact.point,
                -impact.normal * (energy / work),
            );
            impact.normal * (mass * speed)
        };
        Response { impulse, broken }
    }
}

// In local box coordinates squared distance to the box is convex along the
// segment. Start at the point nearest its centre. A flat minimum then gives
// centre-of-bumper height, rather than the lower edge of the contact patch.
fn closest(start: Vec3, axis: Vec3, box_axes: [Vec3; 3]) -> (Vec3, Vec3) {
    let half = box_axes.map(Vec3::length);
    let basis = box_axes.map(Vec3::normalize);
    let gap = |p: Vec3| {
        basis
            .into_iter()
            .zip(half)
            .fold(Vec3::ZERO, |sum, (unit, h)| {
                let d = unit.dot(p);
                sum + unit * (d.clamp(-h, h) - d)
            })
    };
    let mut lo = 0.;
    let mut hi = 1.;
    let mut t = (-start.dot(axis) / axis.length_squared()).clamp(lo, hi);
    for _ in 0..20 {
        let p = start + axis * t;
        let offset = gap(p);
        let slope = offset.dot(axis);
        if slope.abs() < 1e-8 {
            return (p, offset);
        }
        if slope > 0. {
            lo = t;
        } else {
            hi = t;
        }
        t = f32::midpoint(lo, hi);
    }
    let p = start + axis * t;
    (p, gap(p))
}

fn sweep_segment(start: SweepBox, end: SweepBox, s: Segment, segment: usize) -> Option<Impact> {
    let delta = end.center - start.center;
    let axis = s.end - s.start;
    let relative = s.start - start.center;
    let mut time = 0.;
    // Advance to the current separating plane. For the small steering step
    // include the closing travel of the corners as the half axes change.
    for _ in 0..20 {
        let box_axes = std::array::from_fn(|i| start.axes[i].lerp(end.axes[i], time));
        let (p, offset) = closest(relative - delta * time, axis, box_axes);
        let distance = offset.length();
        let normal = if distance > 1.0e-7 {
            offset / distance
        } else {
            (-p).normalize()
        };
        let spin: f32 = end
            .axes
            .into_iter()
            .zip(start.axes)
            .map(|(a, b)| (a - b).dot(normal).abs())
            .sum();
        let closing = spin - delta.dot(normal);
        if closing <= 0.0 {
            return None;
        }
        let gap = distance - s.radius;
        if gap <= 1.0e-5 {
            return Some(Impact {
                time,
                point: start.center + (delta * time + p + normal * s.radius),
                normal,
                segment,
            });
        }
        time += gap / closing;
        if time > 1.0 {
            return None;
        }
    }
    None
}
