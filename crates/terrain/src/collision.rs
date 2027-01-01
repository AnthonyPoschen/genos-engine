//! Static scenery in world metres. glTF nodes ending in `.solid` block
//! movement. Use `.ground` for steps and `.deck` for elevated paths.

mod damage;
mod strength;
pub use strength::{Fatigue, Strength};
mod fracture;
pub use fracture::{Fracture, Load, Strike};
pub mod debris;
mod shards;
pub use shards::prepare_model;
mod patch;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod paging;
pub use patch::{Surface, SurfaceContact};
mod query;
mod trace;
mod wheel;
pub use wheel::WheelContact;
use damage::Damage;
pub use damage::Piece;
use genos_math::{Mat4, Vec3};
use std::ops::Range;
use std::sync::RwLock;
pub use trace::{Passage, Trace};

type Face = [Vec3; 3];
const STEP_M: f32 = 0.5;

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

    /// Test static occupancy, including boxes that start inside each other.
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        let delta = other.center - self.center;
        let separated = |axis| delta.dot(axis).abs() > self.radius(axis) + other.radius(axis);
        !self.axes.into_iter().chain(other.axes).any(separated)
            && !self
                .axes
                .iter()
                .any(|a| other.axes.iter().any(|b| separated(a.cross(*b))))
    }

    fn radius(self, axis: Vec3) -> f32 {
        self.axes.iter().map(|v| v.dot(axis).abs()).sum()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Contact on the obstacle in world metres.
    pub point: Vec3,
    /// First contact as a fraction of the requested step.
    pub time: f32,
    /// Outward unit normal, pointing back towards the moving box.
    pub normal: Vec3,
    /// Zero-based triangle in solid import order. A parked hull has no source triangle.
    pub triangle: Option<usize>,
}

fn nearest(center: Vec3, face: Face) -> Vec3 {
    let [a, b, c] = face.map(|p| p - center);
    let normal = (b - a).cross(c - a).normalize();
    let projected = normal * a.dot(normal);
    let mut inside = normal != Vec3::ZERO;
    let mut best = a;
    for (start, end) in [(a, b), (b, c), (c, a)] {
        let edge = end - start;
        inside &= edge.cross(projected - start).dot(normal) >= 0.;
        let fraction = -start.dot(edge) / edge.length_squared().max(1e-12);
        let on_edge = start + edge * fraction.clamp(0., 1.);
        if on_edge.length_squared() < best.length_squared() {
            best = on_edge;
        }
    }
    center + if inside { projected } else { best }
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
    fn test(&mut self, face: Face, triangle: Option<usize>) {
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
            let center = self.start.center + self.delta * enter;
            self.hit = Some(Hit {
                point: nearest(center, face),
                time: enter,
                normal: normal.normalize(),
                triangle,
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

#[derive(Debug)]
struct Triangle {
    id: usize,
    points: Face,
}

#[derive(Default, Debug)]
struct Index {
    faces: Vec<Triangle>,
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    pages: Option<std::sync::Arc<paging::Pages>>,
    tree: Vec<Node>,
}

/// Resident scenery shared by the driving and walking controls.
#[derive(Default, Debug)]
pub struct Obstacles {
    grades: RwLock<std::sync::Arc<crate::grade::Grades>>,
    solid: Index,
    solid_materials: Vec<(Range<usize>, std::sync::Arc<str>)>,
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    stream: Option<paging::Stream>,
    ground: Index,
    deck: Index,
    walking: Index,
    patches: patch::Patches,
    pieces: Vec<(Range<usize>, Piece)>,
    damage: RwLock<Damage>,
    fracture: fracture::Panels,
    rubble: RwLock<debris::Rubble>,
}

impl Obstacles {
    /// Insert the visible triangles once, applying the glTF node transform.
    ///
    /// # Errors
    /// Reports invalid mesh or vertex references in collision geometry.
    pub fn add_model(&mut self, model: &genos_load::GltfScene) -> Result<(), String> {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        self.stop_streaming();
        let names: Vec<_> = model.materials.iter()
            .map(|m| m.name.as_deref().map(std::sync::Arc::<str>::from))
            .collect();
        let split = fracture::source_names(model);
        for instance in &model.instances {
            let name = instance.node_name.as_deref().unwrap_or_default();
            if split.contains(name) {
                continue;
            }
            let transform = Mat4::from_cols(instance.transform);
            let mesh = model
                .meshes
                .get(instance.mesh)
                .ok_or("missing collision mesh")?;
            if name.starts_with("loose.") {
                if !name.contains('~') {
                    self.rubble
                        .get_mut()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .add_loose(name, mesh, transform)?;
                }
                continue;
            }
            let index = match name.rsplit_once('.') {
                Some((_, "walk")) => &mut self.walking,
                Some((_, "solid" | "shard")) => &mut self.solid,
                Some((_, "debris" | "rubble")) => continue,
                _ => {
                    let deck = name.strip_suffix(".deck");
                    self.patches.add_mesh(
                        name,
                        mesh,
                        &model.materials,
                        transform,
                    )?;
                    if deck.is_some() {
                        &mut self.deck
                    } else if name.ends_with(".ground") {
                        &mut self.ground
                    } else {
                        continue;
                    }
                }
            };
            let first = index.faces.len();
            let solid = name.ends_with(".solid") || name.ends_with(".shard");
            for part in &mesh.primitives {
                let start = index.faces.len();
                index.add_part(part, transform)?;
                if solid && start < index.faces.len() {
                    if let Some(Some(material)) = part.material.and_then(|i| names.get(i)) {
                        self.solid_materials.push((start..index.faces.len(), material.clone()));
                    }
                }
            }
            let faces = &index.faces;
            if let Some(piece) =
                self.fracture
                    .register(name, first..faces.len(), &faces[first..], mesh)
            {
                self.pieces.push((first..faces.len(), piece));
            } else if let Some(piece) = Piece::from_node(name) {
                self.pieces.push((first..faces.len(), piece));
            }
        }
        Ok(())
    }

    /// Authored material of the solid triangle returned by `Trace::stopped_by`.
    /// Triangle IDs survive tree reordering and collision paging.
    #[must_use]
    pub fn solid_material(&self, triangle: usize) -> Option<&str> {
        let i = self.solid_materials.partition_point(|(range, _)| range.end <= triangle);
        let (range, name) = self.solid_materials.get(i)?;
        range.contains(&triangle).then_some(name.as_ref())
    }

    /// Construct the acceleration trees after adding the last model.
    pub fn build(&mut self) {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        self.stop_streaming();
        self.solid.build();
        self.ground.build();
        self.deck.build();
        self.walking.build();
        self.patches.build();
    }

    /// Number of triangles that can block a sweep.
    #[must_use]
    pub fn triangles(&self) -> usize {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if let Some(pages) = &self.solid.pages {
            return pages.len();
        }
        self.solid.faces.len()
    }

    #[must_use]
    pub fn ground_triangles(&self) -> usize {
        self.ground.faces.len()
    }

    #[must_use]
    pub fn deck_triangles(&self) -> usize {
        self.deck.faces.len()
    }

    /// Number of character-only support triangles in the terrain model.
    #[must_use]
    pub fn walking_triangles(&self) -> usize {
        self.walking.faces.len()
    }

    /// Resolve a character's feet against a `.walk` surface near the selected
    /// physical floor. The vertical window keeps other storeys independent.
    /// Pass the result of `support_height` as `physical_y`. Wheels and other
    /// bodies should keep using that physical height directly.
    #[must_use]
    pub fn walking_height(&self, at: Vec3, physical_y: f32) -> f32 {
        const RISER: f32 = 0.24;
        let low = Vec3::new(at.x, physical_y - RISER, at.z);
        self.walking.highest(low, physical_y + RISER).unwrap_or(physical_y)
    }

    /// Highest `.ground` surface up to 0.5 m above the resident floor at Y.
    #[must_use]
    pub fn ground_height(&self, at: Vec3) -> Option<f32> {
        self.ground.highest(at, at.y + STEP_M)
    }

    /// Select the highest deck up to 0.5 m above the eye, body or wheel hub.
    /// Resident terrain and steps remain the lower limit.
    #[must_use]
    pub fn support_height(&self, at: Vec3, terrain_y: f32) -> f32 {
        let mut floor = Vec3::new(at.x, terrain_y, at.z);
        floor.y = self.ground_height(floor).unwrap_or(terrain_y);
        self.deck.highest(floor, at.y + STEP_M).unwrap_or(floor.y)
    }
}

impl Index {
    fn highest(&self, at: Vec3, upper_y: f32) -> Option<f32> {
        let bounds = Bounds {
            lo: at,
            hi: Vec3::new(at.x, upper_y, at.z),
        };
        let mut height = None;
        self.visit(0, bounds, &mut |face| {
            let Some(y) = face.height_at(at) else {
                return;
            };
            if (height.unwrap_or(at.y)..=bounds.hi.y).contains(&y) {
                height = Some(y);
            }
        });
        height
    }

    fn add_part(&mut self, part: &genos_load::Primitive, transform: Mat4) -> Result<(), String> {
        for indices in part.indices.as_chunks::<3>().0 {
            let mut face = [Vec3::ZERO; 3];
            for (point, &index) in face.iter_mut().zip(indices) {
                let [x, y, z] = *usize::try_from(index)
                    .ok()
                    .and_then(|i| part.positions.get(i))
                    .ok_or("missing collision vertex")?;
                *point = transform.transform_point(Vec3::new(x, y, z));
            }
            self.faces.push(Triangle {
                id: self.faces.len(),
                points: face,
            });
        }
        Ok(())
    }

    fn build(&mut self) {
        self.tree.clear();
        if !self.faces.is_empty() {
            self.split(0..self.faces.len());
        }
    }

    fn split(&mut self, range: Range<usize>) -> usize {
        let mut bounds = Bounds::point(self.faces[range.start].points[0]);
        for point in self.faces[range.clone()]
            .iter()
            .flat_map(|face| face.points)
        {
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
            let key = |face: &Triangle| {
                let [a, b, c] = face.points;
                (a + b + c).dot(axis)
            };
            self.faces[range.clone()].select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let pivot = range.start + mid;
            let left = self.split(range.start..pivot);
            let right = self.split(pivot..range.end);
            self.tree[index].children = Some([left, right]);
        }
        index
    }

    fn visit(&self, index: usize, bounds: Bounds, test: &mut impl FnMut(&Triangle)) {
        let Some(node) = self.tree.get(index) else {
            return;
        };
        if !node.bounds.overlaps(bounds) {
            return;
        }
        if let Some([left, right]) = node.children {
            self.visit(left, bounds, test);
            self.visit(right, bounds, test);
        } else {
            #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
            if let Some(pages) = &self.pages {
                pages.visit(node.faces.clone(), test);
                return;
            }
            for face in &self.faces[node.faces.clone()] {
                test(face);
            }
        }
    }
}

impl Obstacles {
    /// Find the first obstruction anywhere along a move, including thin panels.
    #[must_use]
    pub fn sweep(&self, start: Hull, end: Hull) -> Option<Hit> {
        if self.solid.tree.is_empty() {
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
        let damage = (!self.pieces.is_empty()).then(|| self.read_damage());
        self.solid.visit(0, bounds, &mut |face| {
            if !damage.as_ref().is_some_and(|state| state.disabled(face.id)) {
                query.test(face.points, Some(face.id));
            }
        });
        query.hit
    }
}

impl Obstacles {
    /// Return the first contact with either the terrain model or a transient hull.
    #[must_use]
    pub fn sweep_with_hulls(&self, start: Hull, end: Hull, parked: &[Hull]) -> Option<Hit> {
        let mut sweep = Sweep {
            start,
            end,
            delta: end.center - start.center,
            hit: self.sweep(start, end),
        };
        for &hull in parked {
            sweep.against_box(hull);
        }
        sweep.hit
    }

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
        self.walk_with_hulls(foot, travel, parked.as_slice(), floor)
    }

    #[must_use]
    pub fn walk_with_hulls(
        &self,
        foot: Vec3,
        travel: Vec3,
        parked: &[Hull],
        floor: &dyn Fn(Vec3) -> Option<f32>,
    ) -> (Vec3, bool) {
        if self.solid.tree.is_empty() && parked.is_empty() {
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
                if let Some(hit) = self.sweep_with_hulls(start, end, parked) {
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
                self.test([center - a - b, center + a - b, center + a + b], None);
                self.test([center - a - b, center + a + b, center - a + b], None);
            }
        }
    }
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
impl Obstacles {
    pub fn stream_collision(&mut self, _eye: [f32; 3], _cells: u16) {}
    pub fn prefetch_collision(&self, _eye: [f32; 3]) {}
}
