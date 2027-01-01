//! Surface probes: cast a ray from a view and report what it hits, so an agent
//! can find the skin behind a point instead of guessing its depth.

use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

/// What a ray hit first.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub point: V3,
    /// The hit face's outward normal.
    pub normal: V3,
    pub face: u64,
    /// The smallest part whose own vertices hold every corner of the face.
    pub part: Option<String>,
    /// Along the ray from its origin.
    pub distance: f64,
    /// The ray met the face's front (its normal points back along the ray).
    pub front: bool,
}

/// Möller–Trumbore: the distance along `dir` to the triangle, if it is ahead.
fn ray_triangle(origin: V3, dir: V3, tri: [V3; 3]) -> Option<f64> {
    let (e1, e2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let across = cross(dir, e2);
    let det = dot(e1, across);
    if det.abs() < 1e-15 {
        return None;
    }
    let inv = 1.0 / det;
    let from = sub(origin, tri[0]);
    let bary_u = dot(from, across) * inv;
    if !(-1e-12..=1.0 + 1e-12).contains(&bary_u) {
        return None;
    }
    let lift = cross(from, e1);
    let bary_v = dot(dir, lift) * inv;
    if bary_v < -1e-12 || bary_u + bary_v > 1.0 + 1e-12 {
        return None;
    }
    let along = dot(e2, lift) * inv;
    (along > 1e-12).then_some(along)
}

impl Mesh {
    /// The first face a ray from `origin` along `dir` meets.
    #[must_use]
    pub fn raycast(&self, origin: V3, dir: V3) -> Option<Hit> {
        self.raycast_faces(origin, dir, self.model.faces.keys().copied())
    }

    /// [`Mesh::raycast`] against only `faces`, in ascending order. The same
    /// hit as the full cast when every face the ray could meet is listed.
    pub(crate) fn raycast_faces(
        &self,
        origin: V3,
        dir: V3,
        faces: impl IntoIterator<Item = u64>,
    ) -> Option<Hit> {
        let dir = unit(dir)?;
        let mut best: Option<(f64, u64)> = None;
        for id in faces {
            let Some(corners) = self.model.faces.get(&id) else {
                continue;
            };
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            for k in 1..pts.len().saturating_sub(1) {
                if let Some(t) = ray_triangle(origin, dir, [pts[0], pts[k], pts[k + 1]]) {
                    if best.is_none_or(|(b, _)| t < b) {
                        best = Some((t, id));
                    }
                }
            }
        }
        let (distance, face) = best?;
        let pts: Vec<V3> = self.model.faces[&face]
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let normal = unit(newell(&pts)).unwrap_or([0.0; 3]);
        Some(Hit {
            point: add(origin, scale(dir, distance)),
            normal,
            face,
            part: self.part_of_face(face),
            distance,
            front: dot(normal, dir) < 0.0,
        })
    }

    /// Look from a view (`yaw` and `pitch` in degrees, as `render_view`) at
    /// the screen point `at` (`[right, up]` in world units from `center`), and
    /// return the first surface the line of sight meets.
    #[must_use]
    pub fn probe(&self, at: [f64; 2], yaw: f64, pitch: f64, center: V3) -> Option<Hit> {
        let camera = crate::shade::Camera {
            yaw,
            pitch,
            center,
            extent: 1.0,
        };
        let (right, up, toward) = camera.axes();
        let on_plane = add(center, add(scale(right, at[0]), scale(up, at[1])));
        self.cast_toward(on_plane, toward)
    }

    /// The first surface met looking at `point` from far along `toward`.
    pub(crate) fn cast_toward(&self, point: V3, toward: V3) -> Option<Hit> {
        let (origin, dir) = self.ray_toward(point, toward)?;
        self.raycast(origin, dir)
    }

    /// A ray from beyond every vertex along `toward`, back through `point`.
    pub(crate) fn ray_toward(&self, point: V3, toward: V3) -> Option<(V3, V3)> {
        let far = self
            .model
            .vertices
            .values()
            .map(|p| length(sub(*p, point)))
            .fold(0.0, f64::max)
            + 1.0;
        let toward = unit(toward)?;
        Some((add(point, scale(toward, far)), scale(toward, -1.0)))
    }

    pub(crate) fn part_of_face(&self, face: u64) -> Option<String> {
        let corners = self.model.faces.get(&face)?;
        self.parts
            .values()
            .filter(|p| corners.iter().all(|c| p.vertices.contains(c)))
            .min_by_key(|p| (p.vertices.len(), p.name.clone()))
            .map(|p| p.name.clone())
    }
}
