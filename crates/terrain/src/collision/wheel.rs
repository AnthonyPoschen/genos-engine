use super::{Bounds, Face, Obstacles, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct WheelContact {
    /// World-space point on the solid.
    pub point: Vec3,
    /// Unit direction from the tread towards the axle.
    pub normal: Vec3,
    /// Radial overlap in metres. Negative values indicate a gap up to 1 cm.
    pub depth: f32,
}

impl Obstacles {
    /// Find independent contacts on the curved tread of a finite cylinder.
    #[must_use]
    pub fn wheel_contacts(
        &self,
        hub: Vec3,
        axle: Vec3,
        radius: f32,
        half_width: f32,
    ) -> Vec<WheelContact> {
        const MARGIN: f32 = 0.01;
        let axle = axle.normalize();
        if self.solid.tree.is_empty() || axle == Vec3::ZERO || radius <= 0. || half_width < 0. {
            return Vec::new();
        }
        let reach = radius + MARGIN;
        let extent = reach.hypot(half_width);
        let half = Vec3::new(extent, extent, extent);
        let bounds = Bounds {
            lo: hub - half,
            hi: hub + half,
        };
        let mut contacts = Vec::new();
        let damage = (!self.pieces.is_empty()).then(|| self.read_damage());
        self.solid.visit(0, bounds, &mut |face| {
            if damage.as_ref().is_some_and(|state| state.disabled(face.id)) {
                return;
            }
            let [a, b, c] = face.points.map(|p| p - hub);
            let plane = (b - a).cross(c - a).normalize();
            let offset = a.dot(plane);
            if offset.abs() > extent || axle.cross(plane).length_squared() < 1e-8 {
                return;
            }
            let Some(point) = closest_tread([a, b, c], axle, half_width) else {
                return;
            };
            let lateral = point.dot(axle);
            let radial = axle * lateral - point;
            let distance = radial.length();
            if distance > reach || distance < 1e-6 {
                return;
            }
            contacts.push(WheelContact {
                point: hub + point,
                normal: radial / distance,
                depth: radius - distance,
            });
        });

        // Break ties in favour of the tread centre on planar faces.
        let rank = |hit: &WheelContact| hit.depth - 0.0001 * (hit.point - hub).dot(axle).abs();
        contacts.sort_unstable_by(|a, b| rank(b).total_cmp(&rank(a)));
        let mut kept = 0;
        for i in 0..contacts.len() {
            let hit = contacts[i];
            // A second triangle can expose an internal seam or a lip
            // behind an existing support plane. Neither adds a constraint.
            let hidden = contacts[..kept].iter().any(|other| {
                let along = (radius - hit.depth) * hit.normal.dot(other.normal);
                along >= radius - other.depth - 0.0001
            });
            if !hidden {
                contacts[kept] = hit;
                kept += 1;
            }
        }
        contacts.truncate(kept);
        contacts
    }
}

// The projected triangle clipped to the tread width is a convex polygon.
// Its closest boundary is either an original edge or a cut at a shoulder.
fn closest_tread(face: Face, axle: Vec3, half_width: f32) -> Option<Vec3> {
    let radial = |p: Vec3| p - axle * p.dot(axle);
    let mut best = None;
    let mut distance = f32::INFINITY;
    let mut segment = |a: Vec3, b: Vec3| {
        let edge = radial(b - a);
        let t = (-radial(a).dot(edge) / edge.length_squared().max(1e-12)).clamp(0., 1.);
        let point = a.lerp(b, t);
        let d = radial(point).length_squared();
        if d < distance - 1e-6 {
            distance = d;
            best = Some(point);
        }
    };
    let [a, b, c] = face;
    let edges = [(a, b), (b, c), (c, a)];
    for cut in [0., -half_width, half_width] {
        let mut first = None;
        for (p, q) in edges {
            let along = (q - p).dot(axle);
            if along.abs() > 1e-8 {
                let t = (cut - p.dot(axle)) / along;
                if (0.0..=1.0).contains(&t) {
                    let hit = p.lerp(q, t);
                    if let Some(start) = first {
                        segment(start, hit);
                    } else {
                        first = Some(hit);
                    }
                }
            }
        }
    }
    for (p, q) in edges {
        let from = p.dot(axle);
        let along = (q - p).dot(axle);
        if along.abs() <= 1e-8 {
            if from.abs() <= half_width {
                segment(p, q);
            }
        } else {
            let left = (-half_width - from) / along;
            let right = (half_width - from) / along;
            let lo = left.min(right).max(0.);
            let hi = left.max(right).min(1.);
            if lo <= hi {
                segment(p.lerp(q, lo), p.lerp(q, hi));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::{Piece, Triangle};

    fn ledge() -> Obstacles {
        let mut world = Obstacles::default();
        let left = -Vec3::X;
        let right = Vec3::X;
        for step in [-Vec3::Y, -Vec3::Z] {
            for points in [
                [left, right, right + step],
                [left, left + step, right + step],
            ] {
                world.solid.faces.push(Triangle {
                    id: world.solid.faces.len(),
                    points,
                });
            }
        }
        world.build();
        world
    }

    #[test]
    fn tread_follows_a_ledge_from_the_face_around_the_corner_to_the_top() {
        let world = ledge();
        for (hub, expected, normal) in [
            (Vec3::new(0., -0.12, 0.48), -Vec3::Y * 0.12, Vec3::Z),
            (Vec3::new(0., -0.40, 0.48), -Vec3::Y * 0.40, Vec3::Z),
            (
                Vec3::new(0., 0.18, 0.24),
                Vec3::ZERO,
                Vec3::new(0., 0.6, 0.8),
            ),
            (Vec3::new(0., 0.505, -0.52), -Vec3::Z * 0.52, Vec3::Y),
        ] {
            let contacts = world.wheel_contacts(hub, Vec3::X, 0.5, 0.15);
            assert_eq!(contacts.len(), 1, "{hub:?} {contacts:?}");
            let hit = contacts[0];
            assert!((hit.point - expected).length() < 1e-5);
            assert!((hit.normal - normal).length() < 1e-5);
            assert!((hit.depth - (0.5 - (hub - expected).length())).abs() < 1e-5);
        }
        assert!(world
            .wheel_contacts(Vec3::new(0., 0.4, 0.4), Vec3::X, 0.5, 0.15)
            .is_empty());
    }

    #[test]
    fn inside_corner_supports_the_wheel_from_both_directions() {
        let world = ledge();
        let contacts = world.wheel_contacts(Vec3::new(0., -0.49, -0.49), Vec3::X, 0.5, 0.15);
        assert_eq!(contacts.len(), 2);
        for normal in [-Vec3::Y, -Vec3::Z] {
            assert!(contacts.iter().any(|hit| hit.normal.dot(normal) > 0.9999));
        }
    }

    #[test]
    fn edge_of_the_tread_only_loads_intact_scenery_within_wheel_width() {
        let mut world = ledge();
        world.pieces.push((
            0..4,
            Piece {
                structure: "house".into(),
                piece: "step".into(),
                role: "wall".into(),
            },
        ));
        let hub = Vec3::new(1.14, -0.5, 0.48);
        assert!(world.wheel_contacts(hub, Vec3::X, 0.5, 0.13).is_empty());
        let contacts = world.wheel_contacts(hub, Vec3::X, 0.5, 0.15);
        assert_eq!(contacts.len(), 1);
        assert!(contacts[0].point.x <= 1.0);
        assert!(world.destroy_piece(0, 1));
        assert!(world.wheel_contacts(hub, Vec3::X, 0.5, 0.15).is_empty());
    }
}
