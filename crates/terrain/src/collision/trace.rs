//! Read-only, game-defined cover responses. A closed mesh can have dozens
//! of faces but only charges a passing effect once per named piece.
use super::{Bounds, Face, Obstacles, Piece, Vec3};

/// An authored gameplay effect. A missing rule blocks the trace.
#[derive(Clone, Copy, Debug)]
pub struct Passage {
    /// Fraction of the incoming effect retained after this piece.
    pub retain: f32,
    /// Blend towards the tangent of the surface, in [0, 1).
    pub deflection: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Trace {
    pub end: Vec3,
    pub direction: Vec3,
    pub remaining: f32,
    pub passed: usize,
    pub stopped_by: Option<usize>,
}

// Point intersection, double-sided. Sweeping a zero-size box loses the
// edge axes and would hit the entire plane outside the triangle.
fn intersect(start: Vec3, ray: Vec3, [a, b, c]: Face) -> Option<(f32, Vec3)> {
    let ab = b - a;
    let ac = c - a;
    let cross = ray.cross(ac);
    let determinant = ab.dot(cross);
    if determinant.abs() <= f32::EPSILON {
        return None;
    }
    let offset = start - a;
    let first_weight = offset.dot(cross) / determinant;
    let edge = offset.cross(ab);
    let other_weight = ray.dot(edge) / determinant;
    let distance = ac.dot(edge) / determinant;
    (first_weight >= 0.
        && other_weight >= 0.
        && first_weight + other_weight <= 1.
        && distance >= 0.)
        .then(|| (distance, ab.cross(ac).normalize()))
}

impl Obstacles {
    /// Trace a non-structural effect over a finite segment. Each rule is
    /// selected by the caller for this effect class and the contacted piece.
    /// Fixed geometry and invalid rules stop it. No hit mutates the scene.
    #[must_use]
    pub fn trace(&self, from: Vec3, to: Vec3, rule: impl Fn(&Piece) -> Option<Passage>) -> Trace {
        let mut length = (to - from).length();
        let mut result = Trace {
            end: from,
            direction: (to - from).normalize(),
            remaining: 1.,
            passed: 0,
            stopped_by: None,
        };
        let mut crossed: Vec<&Piece> = vec![];
        while length > 0. {
            let start = result.end;
            let ray = result.direction;
            let end = start + ray * length;
            let mut bounds = Bounds::point(start);
            bounds.include(end);
            let mut nearest = None;
            let state = self.read_damage();
            self.solid.visit(0, bounds, &mut |face| {
                if state.disabled(face.id) {
                    return;
                }
                let Some((distance, normal)) = intersect(start, ray, face.points) else {
                    return;
                };
                if distance > length || self.piece(face.id).is_some_and(|p| crossed.contains(&p)) {
                    return;
                }
                if nearest.is_none_or(|(d, id, _)| (distance, face.id) < (d, id)) {
                    nearest = Some((distance, face.id, normal));
                }
            });
            drop(state);
            let Some((distance, id, normal)) = nearest else {
                result.end = end;
                break;
            };
            result.end += ray * distance;
            length -= distance;
            let passage = self
                .piece(id)
                .and_then(|p| rule(p).map(|effect| (p, effect)));
            let Some((piece, effect)) = passage.filter(|(_, effect)| {
                effect.retain > 0. && effect.retain < 1. && (0. ..1.).contains(&effect.deflection)
            }) else {
                result.remaining = 0.;
                result.stopped_by = Some(id);
                break;
            };
            crossed.push(piece);
            result.passed += 1;
            result.remaining *= effect.retain;
            result.direction = (ray - normal * (ray.dot(normal) * effect.deflection)).normalize();
        }
        result
    }
}

impl Obstacles {
    /// First triangle of this placed primitive, if its material has a name.
    /// Instances that share the same mesh still have distinct groups.
    #[must_use]
    pub fn solid_group(&self, triangle: usize) -> Option<usize> {
        let i = self
            .solid_materials
            .partition_point(|(range, _)| range.end <= triangle);
        let (range, _) = self.solid_materials.get(i)?;
        range.contains(&triangle).then_some(range.start)
    }

    /// Return each enabled solid face on a finite segment, ordered by
    /// distance in metres, then triangle ID. Normals follow mesh winding.
    /// A ray along a shared edge can report both triangles at one distance.
    #[must_use]
    pub fn ray_faces(&self, from: Vec3, to: Vec3) -> Vec<(f32, usize, Vec3)> {
        let mut hits = Vec::new();
        let delta = to - from;
        let length = delta.length();
        if !length.is_finite() || length <= 0. {
            return hits;
        }
        let direction = delta / length;
        let mut bounds = Bounds::point(from);
        bounds.include(to);
        let state = self.read_damage();
        self.solid.visit(0, bounds, &mut |face| {
            if state.disabled(face.id) {
                return;
            }
            if let Some((distance, normal)) = intersect(from, direction, face.points) {
                if distance <= length {
                    hits.push((distance, face.id, normal));
                }
            }
        });
        drop(state);
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        hits
    }
}
