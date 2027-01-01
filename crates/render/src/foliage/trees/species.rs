//! Supply mesh-specific bind geometry only when a shared plant becomes interactive.
use super::{vertex, Arc, Geometry, PlantMesh, Segment, Vec3};

#[derive(Clone)]
pub(super) struct Binding {
    pub mesh: Arc<PlantMesh>,
    pub yaw: f32,
    pub height: f32,
    pub radii: Vec<f32>,
}

impl std::fmt::Debug for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Binding")
            .field("vertices", &self.mesh.vertices.len())
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
struct Sample {
    point: Vec3,
    normal: Vec3,
    color: [f32; 3],
}

impl Sample {
    fn lerp(self, b: Self, t: f32) -> Self {
        Self {
            point: self.point.lerp(b.point, t),
            normal: self.normal.lerp(b.normal, t).normalize(),
            color: std::array::from_fn(|i| self.color[i] + (b.color[i] - self.color[i]) * t),
        }
    }
}

fn distance2(point: Vec3, s: Segment) -> f32 {
    let dir = s.end - s.start;
    let v = point - s.start;
    let t = (v.dot(dir) / dir.length_squared().max(1e-12)).clamp(0., 1.);
    (v - dir * t).length_squared()
}

pub(super) fn bind(
    mesh: Arc<PlantMesh>,
    yaw: f32,
    height: f32,
    rest: &[Segment],
) -> (Geometry, Binding) {
    let (sin, cos) = yaw.sin_cos();
    let rotate = |[x, y, z]: [f32; 3]| Vec3::new(cos * x - sin * z, y, sin * x + cos * z);
    let mut radii = vec![0_f32; rest.len()];
    let mut geometry = Geometry::with_capacity(mesh.vertices.len());
    let mut emit = |tri: [Sample; 3], joint: usize| {
        for v in tri {
            radii[joint] = radii[joint].max((v.point - rest[joint].start).length());
            vertex(
                &mut geometry,
                u16::try_from(joint).unwrap_or_default(),
                v.point,
                v.normal,
                v.color,
            );
        }
    };
    let cuts: Vec<_> = rest
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.cut_from.map(|j| (i, j)))
        .collect();
    for i in (0..mesh.vertices.len()).step_by(3) {
        let tri = [i, i + 1, i + 2].map(|k| Sample {
            point: rotate(mesh.vertices[k]) * height,
            normal: rotate(mesh.normals[k]),
            color: mesh.colors[k],
        });
        let center = (tri[0].point + tri[1].point + tri[2].point) / 3.;
        let mut nearest = 0;
        let mut best = f32::MAX;
        for (j, &segment) in rest.iter().enumerate() {
            let d = distance2(center, segment);
            if d < best {
                best = d;
                nearest = j;
            }
        }
        // A low strike can run through a single long bark triangle. Split it
        // at the actual cut instead of dragging the foot along with the crown.
        if let Some(&(lower, upper)) = cuts.iter().find(|&&(a, b)| nearest == a || nearest == b) {
            let stump = rest[lower];
            let axis = stump.end - stump.start;
            let side = tri.map(|v| (v.point - stump.end).dot(axis));
            if side.iter().any(|d| *d < 0.) && side.iter().any(|d| *d > 0.) {
                for (sign, joint) in [(-1., lower), (1., upper)] {
                    let mut clipped = [tri[0]; 4];
                    let mut n = 0;
                    for a in 0..3 {
                        let b = (a + 1) % 3;
                        if sign * side[a] >= 0. {
                            clipped[n] = tri[a];
                            n += 1;
                        }
                        if side[a] * side[b] < 0. {
                            clipped[n] = tri[a].lerp(tri[b], side[a] / (side[a] - side[b]));
                            n += 1;
                        }
                    }
                    for k in 2..n {
                        emit([clipped[0], clipped[k - 1], clipped[k]], joint);
                    }
                }
                continue;
            }
        }
        emit(tri, nearest);
    }
    (
        geometry,
        Binding {
            mesh,
            yaw,
            height,
            radii,
        },
    )
}
