use super::Segment;
use genos_math::Vec3;
use genos_physics::{point::Contact, Body, GRAVITY};

#[derive(Clone, Debug)]
struct Part {
    index: usize,
    start: Vec3,
    end: Vec3,
}

#[derive(Clone, Debug)]
pub(super) struct Fallen {
    pub(super) body: Body,
    parts: Vec<Part>,
}

impl Fallen {
    pub(super) fn contains(&self, index: usize) -> bool {
        self.parts.iter().any(|p| p.index == index)
    }

    pub(super) fn sever(
        segments: &mut [Segment],
        root: usize,
        point: Vec3,
        impulse: Vec3,
        ground: f32,
    ) -> Self {
        let origin = segments[root].start;
        let mut parts = Vec::new();
        let mut mass = 0.0;
        let mut center = Vec3::ZERO;
        for i in root..segments.len() {
            let segment = segments[i];
            if segment.detached
                || (i != root && !segment.parent.is_some_and(|p| segments[p].detached))
            {
                continue;
            }
            segments[i].detached = true;
            let start = segment.start - origin;
            let end = segment.end - origin;
            let volume = std::f32::consts::PI * segment.radius.powi(2) * (end - start).length();
            let weight = volume * 500.0;
            mass += weight;
            center += (start + end) * (0.5 * weight);
            parts.push(Part {
                index: i,
                start,
                end,
            });
        }
        center = center / mass;
        let mut half = Vec3::ZERO;
        for part in &mut parts {
            part.start -= center;
            part.end -= center;
            let radius = segments[part.index].radius;
            for endpoint in [part.start, part.end] {
                half.x = half.x.max(endpoint.x.abs() + radius);
                half.y = half.y.max(endpoint.y.abs() + radius);
                half.z = half.z.max(endpoint.z.abs() + radius);
            }
        }
        let mut body = Body::cuboid(origin + center, mass, half);
        body.friction = 0.72;
        // A ground cut pushes the trunk against its anchored foot. Model
        // the foot's reaction by transmitting the horizontal kick through
        // the centre instead of rotating in place against the floor.
        let arm = if origin.y - ground <= segments[root].radius {
            point - origin
        } else {
            point - body.position
        };
        // Most of a vehicle strike is resisted by the anchored wood. Bound
        // the portion carried away by a light severed branch.
        let kick = impulse.normalize() * impulse.length().min(mass * 6.0);
        body.apply_impulse(arm, kick);
        Self { body, parts }
    }

    // Use the same support as the ground solver. A resting branch continues
    // pressing the grass after its rigid body goes to sleep.
    pub(super) fn support(&self, segments: &[Segment]) -> Option<crate::Contact> {
        self.parts
            .iter()
            .map(|part| {
                let s = segments[part.index];
                let center = if s.start.y < s.end.y { s.start } else { s.end };
                crate::Contact {
                    center,
                    radius: s.radius,
                    velocity: self.body.velocity_at(center - self.body.position),
                    mass: self.body.inverse_mass.recip(),
                }
            })
            .min_by(|a, b| (a.center.y - a.radius).total_cmp(&(b.center.y - b.radius)))
    }

    pub(super) fn step(&mut self, dt: f32, height: f32, segments: &mut [Segment]) {
        let body = &mut self.body;
        if body.sleeping {
            return;
        }
        body.velocity += GRAVITY * dt;
        body.position += body.velocity * dt;
        body.advance_rotation(dt);
        let mut support = Vec3::new(0.0, height, 0.0);
        for part in &self.parts {
            let segment = &mut segments[part.index];
            segment.start = body.position + body.orientation.rotate(part.start);
            segment.end = body.position + body.orientation.rotate(part.end);
            for endpoint in [segment.start, segment.end] {
                let bottom = endpoint - Vec3::Y * segment.radius;
                if bottom.y < support.y {
                    support = bottom;
                }
            }
        }
        if support.y >= height {
            return;
        }
        let arm = support - body.position;
        let mut ground = Body::plane(Vec3::Y, height);
        let mut contact = Contact::new(body, &ground, arm, Vec3::ZERO, Vec3::Y);
        contact.solve(body, &mut ground);
        let lift = height - support.y;
        body.position.y += lift;
        for part in &self.parts {
            let segment = &mut segments[part.index];
            segment.start.y += lift;
            segment.end.y += lift;
        }
        if body.velocity.length_squared() < 0.015 && body.angular_velocity.length_squared() < 0.0625
        {
            body.sleep_time += dt;
            body.sleeping = body.sleep_time >= 0.5;
        } else {
            body.sleep_time = 0.0;
        }
    }
}
