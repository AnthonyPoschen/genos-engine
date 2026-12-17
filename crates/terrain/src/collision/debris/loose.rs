use super::{box_body, Body, Fragment, Hull, Mat4, Rubble, Vec3, World};
use genos_load::GltfMesh;
use std::collections::BTreeMap;

// Shard IDs are zero-based indices into the imported fracture cells.
pub(super) const FIRST: usize = 1 << (usize::BITS - 1);
const WOOD_KG_PER_M3: f32 = 520.;
const BREAK_IMPULSE_PER_KG: f32 = 8.;

#[derive(Debug, Default)]
pub(super) struct Loose {
    ids: BTreeMap<String, usize>,
    items: BTreeMap<usize, Item>,
}

#[derive(Debug)]
struct Item {
    hull: Hull,
    parts: Vec<Hull>,
    broken: bool,
}

impl Loose {
    pub(super) fn body_id(&self, id: usize) -> Option<usize> {
        if id < FIRST {
            return Some(id);
        }
        let (&first, item) = self.items.range(..=id).next_back()?;
        (id - first < item.parts.len()).then_some(if item.broken { id } else { first })
    }
}

impl Rubble {
    /// Import one sleeping body. Each consecutive group of 36 indices is a box.
    ///
    /// # Errors
    /// Reject duplicate names, empty meshes and invalid boxes.
    pub fn add_loose(
        &mut self,
        name: &str,
        mesh: &GltfMesh,
        transform: Mat4,
    ) -> Result<(), String> {
        if self.loose.ids.contains_key(name) {
            return Err(format!("duplicate loose item {name}"));
        }
        let item = Item::read(mesh, transform).ok_or_else(|| format!("invalid boxes in {name}"))?;
        let first = self
            .loose
            .items
            .last_key_value()
            .map_or(FIRST, |(&id, prev)| id + prev.parts.len());
        self.place_item(first, &item);
        self.loose.ids.insert(name.to_owned(), first);
        self.loose.items.insert(first, item);
        Ok(())
    }

    /// Add the box number in primitive and index order to get its pose ID.
    #[must_use]
    pub fn loose_id(&self, name: &str) -> Option<usize> {
        self.loose.ids.get(name).copied()
    }

    /// Imported items, awake loose bodies and broken items.
    #[must_use]
    pub fn loose_stats(&self) -> (usize, usize, usize) {
        let awake = self
            .fragments
            .range(FIRST..)
            .filter(|(_, f)| !self.world.bodies[f.body].sleeping)
            .count();
        let broken = self.loose.items.values().filter(|item| item.broken).count();
        (self.loose.items.len(), awake, broken)
    }

    #[must_use]
    pub fn loose_changed(&self) -> bool {
        self.loose.items.iter().any(|(id, item)| {
            let body = &self.world.bodies[self.fragments[id].body];
            item.broken
                || !body.sleeping
                || body.position != item.hull.center - self.origin
                || body.orientation != item.hull.orientation()
        })
    }

    /// Clear released rubble and restore the original pose and parts of each item.
    pub fn reset(&mut self) {
        let mut loose = std::mem::take(&mut self.loose);
        *self = Self::default();
        for (&first, item) in &mut loose.items {
            item.broken = false;
            self.place_item(first, item);
        }
        self.loose = loose;
    }

    fn place_item(&mut self, first: usize, item: &Item) {
        if self.fragments.is_empty() && self.walls.is_empty() {
            self.origin = item.hull.center;
        }
        let mass: f32 = item.parts.iter().map(|h| mass(*h)).sum();
        let mut body = box_body(item.hull, self.origin, mass);
        body.sleeping = true;
        self.fragments
            .insert(first, Fragment::loose(&mut self.world, item.hull, body));
    }

    pub(super) fn break_loose(&mut self) {
        for (&first, item) in &mut self.loose.items {
            if item.broken || item.parts.len() < 2 {
                continue;
            }
            let fragment = &self.fragments[&first];
            let parent = &self.world.bodies[fragment.body];
            if parent.sleeping || parent.normal_impulse * parent.inverse_mass < BREAK_IMPULSE_PER_KG
            {
                continue;
            }
            let parent = *parent;
            let rotation = Mat4::from_quat(parent.orientation) * fragment.inverse_rest;
            self.world.remove(fragment.body);
            item.broken = true;
            for (i, &rest) in item.parts.iter().enumerate() {
                let arm = rotation.transform_vector(rest.center - item.hull.center);
                let hull = Hull {
                    center: parent.position + arm,
                    axes: rest.axes.map(|axis| rotation.transform_vector(axis)),
                };
                let mut body = box_body(hull, Vec3::ZERO, mass(rest));
                body.velocity = parent.velocity_at(arm);
                body.angular_velocity = parent.angular_velocity;
                self.fragments
                    .insert(first + i, Fragment::loose(&mut self.world, rest, body));
            }
        }
    }
}

impl Fragment {
    fn loose(world: &mut World, rest: Hull, mut body: Body) -> Self {
        let [x, y, z] = rest.axes.map(Vec3::length);
        body.friction = 0.48;
        body.restitution = 0.06;
        Self {
            body: world.insert(body),
            rest: rest.center,
            inverse_rest: Mat4::from_quat(rest.orientation()).inverse(),
            half: Vec3::new(x, y, z),
        }
    }
}

fn mass(hull: Hull) -> f32 {
    let [x, y, z] = hull.axes.map(Vec3::length);
    8. * x * y * z * WOOD_KG_PER_M3
}

impl Item {
    fn read(mesh: &GltfMesh, transform: Mat4) -> Option<Self> {
        let mut parts = Vec::new();
        let mut points = Vec::new();
        for primitive in &mesh.primitives {
            let (boxes, remainder) = primitive.indices.as_chunks::<36>();
            if !remainder.is_empty() {
                return None;
            }
            for indices in boxes {
                let start = points.len();
                for &index in indices {
                    let [x, y, z] = *primitive.positions.get(usize::try_from(index).ok()?)?;
                    points.push(transform.transform_point(Vec3::new(x, y, z)));
                }
                parts.push(upright_box(&points[start..])?);
            }
        }
        Some(Self {
            hull: upright_box(&points)?,
            parts,
            broken: false,
        })
    }
}

fn upright_box(points: &[Vec3]) -> Option<Hull> {
    let origin = *points.first()?;
    let mut normal = Vec3::ZERO;
    for &[a, b, c] in points.as_chunks::<3>().0 {
        let mut n = (b - a).cross(c - a);
        n.y = 0.;
        if n.length_squared() > normal.length_squared() {
            normal = n;
        }
    }
    let z = normal.normalize();
    let mut hull = Hull {
        center: origin,
        axes: [Vec3::Y.cross(z), Vec3::Y, z],
    };
    for axis in &mut hull.axes {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &p in points {
            let value = (p - origin).dot(*axis);
            lo = lo.min(value);
            hi = hi.max(value);
        }
        if !hi.is_finite() || !lo.is_finite() || hi <= lo {
            return None;
        }
        hull.center += *axis * f32::midpoint(lo, hi);
        *axis = *axis * (0.5 * (hi - lo));
    }
    Some(hull)
}

#[cfg(test)]
mod tests {
    use super::{GltfMesh, Hull, Mat4, Rubble, Vec3};
    use crate::collision::debris::STEP;
    use genos_load::Primitive;

    const ORIGIN: Vec3 = Vec3::new(18_000., 400., -17_000.);
    const NAME: &str = "loose.home.bench.wood";

    fn bench() -> GltfMesh {
        let mut wood = Primitive::default();
        for (origin, half) in [
            (Vec3::new(-0.55, 0.2, 0.), Vec3::new(0.04, 0.2, 0.17)),
            (Vec3::new(0.55, 0.2, 0.), Vec3::new(0.04, 0.2, 0.17)),
            (Vec3::new(0., 0.43, 0.), Vec3::new(0.7, 0.03, 0.195)),
        ] {
            let base = u32::try_from(wood.positions.len()).unwrap_or_default();
            let cell = genos_fracture::box_cell(origin - half, origin + half);
            wood.positions
                .extend(cell.vertices.into_iter().map(|p| [p.x, p.y, p.z]));
            for face in cell.faces {
                wood.indices
                    .extend([0, 1, 2, 0, 2, 3].map(|i| base + u32::from(face[i])));
            }
        }
        GltfMesh {
            primitives: vec![wood],
            ..GltfMesh::default()
        }
    }

    fn drive(speed: f32) -> Result<(Rubble, usize), String> {
        let mut rubble = Rubble::default();
        let pose = Mat4::from_translation(ORIGIN) * Mat4::from_axis_angle(Vec3::Y, 0.22);
        let mesh = bench();
        rubble.add_loose(NAME, &mesh, pose)?;
        let id = rubble.loose_id(NAME).ok_or("missing bench")?;
        let mut velocity = Vec3::Z * speed;
        let mut center = ORIGIN + Vec3::new(0., 0.62, -2.25);
        for _ in 0..30 {
            let car = Hull::new(Mat4::IDENTITY, center, Vec3::new(1., 0.43, 1.8));
            velocity += rubble.step(STEP, &|_| Some(ORIGIN.y), Some((car, velocity, 2400.)));
            center += velocity * STEP;
        }
        assert!(velocity.z < speed, "no impulse on the chassis");
        Ok((rubble, id))
    }

    #[test]
    fn a_slow_push_moves_the_whole_bench() -> Result<(), String> {
        let (rubble, id) = drive(1.5)?;
        assert!(rubble.loose_changed());
        let legs = rubble.pose(id).ok_or("missing legs")?;
        assert!(legs.transform_point(ORIGIN).z > ORIGIN.z + 0.10);
        assert_eq!(Some(legs), rubble.pose(id + 2));
        assert_eq!(rubble.stats(), (0, 0, 0.));
        Ok(())
    }

    #[test]
    fn a_hard_hit_separates_the_seat_and_reset_restores_every_part() -> Result<(), String> {
        let (mut rubble, id) = drive(13.)?;
        let leg = rubble.pose(id).ok_or("missing leg")?;
        let seat = rubble.pose(id + 2).ok_or("missing seat")?;
        let end = ORIGIN + Vec3::new(-0.55, 0.4, 0.);
        let gap = (leg.transform_point(end) - seat.transform_point(end)).length();
        assert!(gap > 0.03, "{gap}");
        assert_eq!(rubble.loose_stats().2, 1);
        rubble.spawn(
            0,
            ORIGIN + Vec3::Y,
            Vec3::new(0.3, 0.3, 0.3),
            Vec3::ZERO,
            30.,
        );
        rubble.reset();
        assert_eq!(rubble.pose(0), None);
        assert_eq!(rubble.loose_id(NAME), Some(id));
        for part in id..id + 3 {
            let rest = rubble.pose(part).ok_or("lost bench after reset")?;
            assert!((rest.transform_point(end) - end).length() < 0.004);
        }
        assert_eq!(rubble.loose_stats(), (1, 0, 0));
        assert!(!rubble.loose_changed());
        Ok(())
    }

    #[test]
    fn distant_items_stay_asleep_without_ground_queries() -> Result<(), String> {
        let mut rubble = Rubble::default();
        let mesh = bench();
        for n in 0..128_u16 {
            let pose = Mat4::from_translation(ORIGIN + Vec3::X * (50. + f32::from(n) * 3.));
            rubble.add_loose(&format!("loose.home{n}.bench.wood"), &mesh, pose)?;
        }
        let queries = std::cell::Cell::new(0);
        let car = Hull::new(Mat4::IDENTITY, ORIGIN, Vec3::new(1., 0.43, 1.8));
        for _ in 0..8 {
            rubble.step(
                STEP,
                &|_| {
                    queries.set(queries.get() + 1);
                    Some(ORIGIN.y)
                },
                Some((car, Vec3::Z * 10., 2400.)),
            );
        }
        assert_eq!(rubble.loose_stats(), (128, 0, 0));
        assert!(!rubble.loose_changed());
        assert_eq!(queries.get(), 0);
        Ok(())
    }
}
