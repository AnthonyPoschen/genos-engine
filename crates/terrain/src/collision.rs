//! Swept movement against static scenery. Only glTF nodes with the .solid
//! suffix participate. Their triangles stay in world metres across LOD swaps.

use genos_math::{Mat4, Vec3};
use std::ops::Range;

type Face = [Vec3; 3];

/// Oriented box in world space. Axes include the half extents.
#[derive(Clone, Copy, Debug)]
pub struct Hull {
    center: Vec3,
    axes: [Vec3; 3],
}

impl Hull {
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

    /// Leave room for kerbs at the feet, and for a small clearance over the eye.
    #[must_use]
    pub fn walker(foot: Vec3) -> Self {
        Self::new(
            Mat4::from_translation(foot),
            Vec3::Y * 1.04,
            Vec3::new(0.3, 0.8, 0.3),
        )
    }

    fn radius(self, axis: Vec3) -> f32 {
        self.axes.iter().map(|v| v.dot(axis).abs()).sum()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// First contact as a fraction of the requested step.
    pub time: f32,
    /// Outward unit normal, pointing back towards the moving box.
    pub normal: Vec3,
}

struct Sweep {
    start: Hull,
    end: Hull,
    delta: Vec3,
    hit: Option<Hit>,
}

impl Sweep {
    // Intersect the time intervals of overlap along the separating axes of
    // a box and triangle. Project relative to the mover to keep precision on
    // regional maps. Each interval includes changes in projected half width
    // between the vehicle's two poses over one small steering step.
    fn test(&mut self, face: Face) {
        let points = face.map(|point| point - self.start.center);
        let edges = [
            points[1] - points[0],
            points[2] - points[1],
            points[0] - points[2],
        ];
        let mut enter = f32::NEG_INFINITY;
        let mut leave = self.hit.map_or(1., |hit| hit.time);
        let mut normal = Vec3::ZERO;
        let mut axis_overlaps = |axis: Vec3| {
            if axis.length_squared() < 1e-14 {
                return true;
            }
            let [a, b, c] = points.map(|point| point.dot(axis));
            let radius = self.start.radius(axis);
            let growth = self.end.radius(axis) - radius;
            let speed = self.delta.dot(axis);
            for (gap, closing, direction) in [
                (a.min(b).min(c) - radius, speed + growth, -axis),
                (-a.max(b).max(c) - radius, -speed + growth, axis),
            ] {
                if closing > 0. {
                    let time = gap / closing;
                    if time > enter {
                        enter = time;
                        normal = direction;
                    }
                } else if gap > 0. {
                    return false;
                } else if closing < 0. {
                    leave = leave.min(gap / closing);
                }
            }
            enter <= leave
        };
        if !axis_overlaps(edges[0].cross(edges[1])) {
            return;
        }
        for axis in self.start.axes {
            if !axis_overlaps(axis) || !edges.iter().all(|e| axis_overlaps(axis.cross(*e))) {
                return;
            }
        }
        // A camera placed inside an object in Free mode must be able to leave.
        if enter >= 0. && leave > 0. {
            self.hit = Some(Hit {
                time: enter,
                normal: normal.normalize(),
            });
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}

impl Bounds {
    fn point(p: Vec3) -> Self {
        Self { lo: p, hi: p }
    }

    fn include(&mut self, p: Vec3) {
        self.lo = Vec3::new(self.lo.x.min(p.x), self.lo.y.min(p.y), self.lo.z.min(p.z));
        self.hi = Vec3::new(self.hi.x.max(p.x), self.hi.y.max(p.y), self.hi.z.max(p.z));
    }

    fn overlaps(self, other: Self) -> bool {
        self.lo.x <= other.hi.x
            && self.hi.x >= other.lo.x
            && self.lo.z <= other.hi.z
            && self.hi.z >= other.lo.z
            && self.lo.y <= other.hi.y
            && self.hi.y >= other.lo.y
    }
}

#[derive(Debug)]
struct Node {
    bounds: Bounds,
    faces: Range<usize>,
    children: Option<[usize; 2]>,
}

/// A resident index, shared by the driving and walking controls.
#[derive(Default, Debug)]
pub struct Obstacles {
    faces: Vec<Face>,
    tree: Vec<Node>,
}

impl Obstacles {
    /// Insert the visible triangles once, applying the glTF node transform.
    ///
    /// # Errors
    /// Reports invalid mesh or vertex references in solid geometry.
    pub fn add_model(&mut self, model: &genos_load::GltfScene) -> Result<(), String> {
        for instance in &model.instances {
            if instance
                .node_name
                .as_deref()
                .and_then(|name| name.strip_suffix(".solid"))
                .is_none()
            {
                continue;
            }
            let transform = Mat4::from_cols(instance.transform);
            let mesh = model
                .meshes
                .get(instance.mesh)
                .ok_or("missing solid mesh")?;
            for part in &mesh.primitives {
                for indices in part.indices.as_chunks::<3>().0 {
                    let mut face = [Vec3::ZERO; 3];
                    for (point, &index) in face.iter_mut().zip(indices) {
                        let [x, y, z] = *usize::try_from(index)
                            .ok()
                            .and_then(|i| part.positions.get(i))
                            .ok_or("missing solid vertex")?;
                        *point = transform.transform_point(Vec3::new(x, y, z));
                    }
                    self.faces.push(face);
                }
            }
        }
        Ok(())
    }

    /// Construct the acceleration tree after adding the last model.
    pub fn build(&mut self) {
        self.tree.clear();
        if !self.faces.is_empty() {
            self.split(0..self.faces.len());
        }
    }

    fn split(&mut self, range: Range<usize>) -> usize {
        let mut bounds = Bounds::point(self.faces[range.start][0]);
        for &point in self.faces[range.clone()].iter().flatten() {
            bounds.include(point);
        }
        let index = self.tree.len();
        self.tree.push(Node {
            bounds,
            faces: range.clone(),
            children: None,
        });
        if range.len() > 12 {
            let extent = bounds.hi - bounds.lo;
            let axis = if extent.x > extent.z {
                Vec3::X
            } else {
                Vec3::Z
            };
            let mid = range.len() / 2;
            let key = |face: &Face| (face[0] + face[1] + face[2]).dot(axis);
            self.faces[range.clone()].select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let pivot = range.start + mid;
            let left = self.split(range.start..pivot);
            let right = self.split(pivot..range.end);
            self.tree[index].children = Some([left, right]);
        }
        index
    }

    #[must_use]
    pub fn triangles(&self) -> usize {
        self.faces.len()
    }

    fn visit(&self, index: usize, bounds: Bounds, sweep: &mut Sweep) {
        let node = &self.tree[index];
        if !node.bounds.overlaps(bounds) {
            return;
        }
        if let Some([left, right]) = node.children {
            self.visit(left, bounds, sweep);
            self.visit(right, bounds, sweep);
        } else {
            for &face in &self.faces[node.faces.clone()] {
                sweep.test(face);
            }
        }
    }

    /// Find the first obstruction anywhere along a move, including thin panels.
    #[must_use]
    pub fn sweep(&self, start: Hull, end: Hull) -> Option<Hit> {
        if self.tree.is_empty() {
            return None;
        }
        let mut bounds = Bounds::point(start.center);
        for body in [start, end] {
            let half = Vec3::new(
                body.radius(Vec3::X),
                body.radius(Vec3::Y),
                body.radius(Vec3::Z),
            );
            bounds.include(body.center - half);
            bounds.include(body.center + half);
        }
        let mut query = Sweep {
            start,
            end,
            delta: end.center - start.center,
            hit: None,
        };
        self.visit(0, bounds, &mut query);
        query.hit
    }
}

impl Obstacles {
    /// Follow the ground in short chords, then slide the remaining horizontal
    /// travel along the first surface. Recast for corners and narrow openings.
    #[must_use]
    pub fn walk(
        &self,
        foot: Vec3,
        travel: Vec3,
        parked: Option<Hull>,
        floor: &dyn Fn(Vec3) -> Option<f32>,
    ) -> (Vec3, bool) {
        if self.tree.is_empty() && parked.is_none() {
            return (travel, false);
        }
        let mut used = Vec3::ZERO;
        let mut remaining = travel;
        let mut blocked = false;
        for _ in 0..3 {
            let length = remaining.length();
            if length <= f32::EPSILON || !length.is_finite() {
                break;
            }
            let direction = remaining / length;
            let mut distance = 0.;
            let feet = |offset| {
                let mut at: Vec3 = foot + used + direction * offset;
                at.y = floor(at)?;
                Some(Hull::walker(at))
            };
            let Some(mut start) = feet(0.) else { break };
            loop {
                let next = length.min(distance + 0.75);
                if next <= distance {
                    return (used, blocked);
                }
                let Some(end) = feet(next) else {
                    return (used, blocked);
                };
                let mut hit = self.sweep(start, end);
                if let Some(car) = parked {
                    let mut sweep = Sweep {
                        start,
                        end,
                        delta: end.center - start.center,
                        hit,
                    };
                    sweep.against_box(car);
                    hit = sweep.hit;
                }
                if let Some(hit) = hit {
                    blocked = true;
                    let n = Vec3::new(hit.normal.x, 0., hit.normal.z).normalize();
                    let approach = -direction.dot(n);
                    let contact = distance + (next - distance) * hit.time;
                    // Leave several f32 increments of separation even 40 km out.
                    let step = (contact - 0.012 / approach.max(0.1)).max(0.);
                    used += direction * step;
                    if approach <= 0. || approach >= 0.99999 {
                        return (used, blocked);
                    }
                    remaining = (direction + n * approach) * (length - step);
                    break;
                }
                if next >= length {
                    return (used + remaining, blocked);
                }
                start = end;
                distance = next;
            }
        }
        (used, blocked)
    }
}

impl Sweep {
    fn against_box(&mut self, hull: Hull) {
        for i in 0..3 {
            let side = hull.axes[i];
            let a = hull.axes[(i + 1) % 3];
            let b = hull.axes[(i + 2) % 3];
            for center in [hull.center - side, hull.center + side] {
                self.test([center - a - b, center + a - b, center + a + b]);
                self.test([center - a - b, center + a + b, center - a + b]);
            }
        }
    }
}
