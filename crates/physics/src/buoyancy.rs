use crate::{solver, water::Water, Body, Presence, WidePos, World};
use genos_math::{f32_from_f64, Quat, Vec3};

pub(crate) mod prefetch;

const DENSITY: f32 = 1_000.0;
const INNER: f32 = 0.211_324_87;
const OUTER: f32 = 0.788_675_1;
const NODES: [f32; 4] = [-OUTER, -INNER, INNER, OUTER];
const WEIGHT: f32 = 1.0 / 16.0;

/// A sealed volume in the body's frame. Use disjoint boxes for separate pontoons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatBox {
    pub center: Vec3,
    pub half_extents: Vec3,
    /// Drag coefficient times area in m² at full immersion.
    pub drag_area: f32,
    /// Vertical damping per kg of displaced water, in inverse seconds.
    pub heave_damping: f32,
}

impl FloatBox {
    #[must_use]
    pub fn new(center: Vec3, half_extents: Vec3) -> Self {
        Self {
            center,
            half_extents,
            drag_area: 4.0 * half_extents.x * half_extents.z,
            heave_damping: 5.0,
        }
    }

    fn valid(self) -> bool {
        let h = self.half_extents;
        finite(self.center)
            && [h.x, h.y, h.z, 8.0 * h.x * h.y * h.z * DENSITY]
                .iter()
                .all(|v| v.is_finite() && *v > 0.0)
            && [self.drag_area, self.heave_damping]
                .iter()
                .all(|v| v.is_finite() && *v >= 0.0)
    }
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Water forces during the last step, before gravity, thrust and contacts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterLoad {
    pub volume_m3: f32,
    pub buoyancy_n: f32,
    pub drag_n: Vec3,
    pub torque_nm: Vec3,
    pub wet_columns: usize,
}

impl WaterLoad {
    const DRY: Self = Self {
        volume_m3: 0.0,
        buoyancy_n: 0.0,
        drag_n: Vec3::ZERO,
        torque_nm: Vec3::ZERO,
        wet_columns: 0,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Floater {
    body: usize,
    volumes: Vec<FloatBox>,
    load: WaterLoad,
}

impl Floater {
    pub(crate) fn wet(&self) -> bool {
        self.load.wet_columns > 0
    }
}

fn lookup(floaters: &[Floater], body: usize) -> Result<usize, usize> {
    floaters.binary_search_by_key(&body, |f| f.body)
}

impl World {
    /// Replace the body's displacement volumes. An empty list removes buoyancy.
    ///
    /// # Errors
    /// Reject inactive or fixed bodies and invalid boxes before changing the world.
    pub fn set_buoyancy(&mut self, body: usize, volumes: Vec<FloatBox>) -> Result<(), String> {
        if volumes.is_empty() {
            self.detach_buoyancy(body);
            return Ok(());
        }
        if !self
            .bodies
            .get(body)
            .is_some_and(|b| b.presence == Presence::Live && b.inverse_mass > 0.0)
        {
            return Err("buoyancy needs a live dynamic body".into());
        }
        if volumes.iter().any(|b| !b.valid()) {
            return Err("float boxes need finite centers, positive extents and nonnegative drag and damping".into());
        }
        let floater = Floater {
            body,
            volumes,
            load: WaterLoad::DRY,
        };
        match lookup(&self.buoyancy, body) {
            Ok(index) => self.buoyancy[index] = floater,
            Err(index) => self.buoyancy.insert(index, floater),
        }
        self.wake(body);
        Ok(())
    }

    pub(crate) fn detach_buoyancy(&mut self, body: usize) {
        if let Ok(index) = lookup(&self.buoyancy, body) {
            self.buoyancy.remove(index);
        }
    }

    #[must_use]
    pub fn water_load(&self, body: usize) -> Option<WaterLoad> {
        lookup(&self.buoyancy, body)
            .ok()
            .map(|index| self.buoyancy[index].load)
    }

    #[must_use]
    pub fn float_boxes(&self, body: usize) -> &[FloatBox] {
        lookup(&self.buoyancy, body).map_or(&[], |index| &self.buoyancy[index].volumes)
    }
}

pub(crate) fn holds_awake(floaters: &[Floater], index: usize) -> bool {
    !floaters.is_empty() && lookup(floaters, index).is_ok_and(|i| floaters[i].wet())
}

pub(crate) fn record_wakes(world: &mut World, dt: f32) {
    let hulls = world
        .buoyancy
        .iter()
        .filter(|floater| floater.wet())
        .filter_map(|floater| {
            let body = world.bodies.get(floater.body)?;
            let volume = floater.volumes.first()?;
            let point = Immersion::point(
                world.origin,
                body.position,
                body.orientation.rotate(volume.center),
            );
            Some((point, body.velocity, volume.half_extents))
        });
    world.water.record_wakes(world.water_seconds, dt, hulls);
}

pub(crate) fn apply(world: &mut World, dt: f32) {
    let seconds = f32_from_f64(world.water_seconds);
    if !world.water.is_empty() {
        world.water_seconds += f64::from(dt);
    }
    let prepared = if world.buoyancy.is_empty() {
        None
    } else {
        prefetch::Batch::take(world, seconds)
    };
    let mut next = 0;
    for index in 0..world.buoyancy.len() {
        let floater = &mut world.buoyancy[index];
        let start = next;
        next += floater.volumes.len();
        floater.load = WaterLoad::DRY;
        let id = floater.body;
        let Some(body) = world.bodies.get(id) else {
            continue;
        };
        if world.water.is_empty() || body.inverse_mass <= 0.0 || body.presence != Presence::Live {
            continue;
        }
        let sample = Immersion {
            body,
            water: &world.water,
            seconds,
            origin: world.origin,
            gravity: (-world.gravity.y).max(0.0),
            dt,
            boxes: floater.volumes.len(),
        };
        for (i, volume) in floater.volumes.iter().enumerate() {
            let cached = prepared.as_ref().map(|batch| batch.samples(start + i));
            sample.integrate(*volume, &mut floater.load, cached);
        }
        let load = floater.load;
        if load.wet_columns == 0 {
            continue;
        }
        if body.sleeping {
            world.wake(id);
        }
        let body = &mut world.bodies[id];
        let force = Vec3::Y * load.buoyancy_n + load.drag_n;
        body.velocity += force * (dt * body.inverse_mass);
        body.angular_velocity += solver::world_inverse_inertia(body, load.torque_nm * dt);
    }
}

struct Immersion<'a> {
    body: &'a Body,
    water: &'a Water,
    seconds: f32,
    origin: WidePos,
    gravity: f32,
    dt: f32,
    boxes: usize,
}

impl Immersion<'_> {
    fn offset(pose: Quat, volume: FloatBox, node: usize) -> Vec3 {
        let h = volume.half_extents;
        pose.rotate(volume.center + Vec3::new(NODES[node / 4] * h.x, 0.0, NODES[node % 4] * h.z))
    }

    fn point(origin: WidePos, p: Vec3, mid: Vec3) -> WidePos {
        WidePos::new(
            origin.x + f64::from(p.x) + f64::from(mid.x),
            origin.y + f64::from(p.y) + f64::from(mid.y),
            origin.z + f64::from(p.z) + f64::from(mid.z),
        )
    }

    fn integrate(
        &self,
        volume: FloatBox,
        load: &mut WaterLoad,
        cached: Option<&prefetch::Samples>,
    ) {
        let h = volume.half_extents;
        let area = 4.0 * h.x * h.z * WEIGHT;
        let pose = self.body.orientation;
        let up = pose.rotate(Vec3::Y);
        for node in 0..16 {
            let mid = Self::offset(pose, volume, node);
            let hit = match cached {
                Some(samples) => samples[node],
                None => self.water.sample(
                    Self::point(self.origin, self.body.position, mid),
                    self.seconds,
                ),
            };
            let Some(water) = hit else { continue };
            let Some((length, offset)) = submerged(h.y, up.y, water.immersion, water.depth) else {
                continue;
            };
            let arm = mid + up * offset;
            let displaced = length * area;
            let lift = DENSITY * displaced * self.gravity;
            let drag_area = volume.drag_area * WEIGHT * (length / (2.0 * h.y));
            let drag = self.drag(
                arm,
                water.velocity,
                drag_area,
                volume.heave_damping * displaced,
            );
            load.volume_m3 += displaced;
            load.buoyancy_n += lift;
            load.drag_n += drag;
            load.torque_nm += arm.cross(Vec3::Y * lift + drag);
            load.wet_columns += 1;
        }
    }

    fn drag(&self, arm: Vec3, water_velocity: Vec3, area: f32, damping: f32) -> Vec3 {
        let relative = water_velocity - self.body.velocity - self.body.angular_velocity.cross(arm);
        let drag = (relative * (0.5 * area * relative.length()) + Vec3::Y * (relative.y * damping))
            * DENSITY;
        let magnitude = drag.length();
        if magnitude <= 0.0 || !magnitude.is_finite() {
            return Vec3::ZERO;
        }
        let direction = drag * magnitude.recip();
        let inverse =
            self.body.inverse_mass + solver::angular_inverse_mass(self.body, arm, direction);
        let share = WEIGHT / f32_from_f64(f64::from(u32::try_from(self.boxes).unwrap_or(u32::MAX)));
        let stop = share * relative.dot(direction).max(0.0) / (inverse * self.dt);
        direction * magnitude.min(stop)
    }
}

fn submerged(half: f32, vertical: f32, immersion: f32, depth: f32) -> Option<(f32, f32)> {
    if vertical.abs() < 1.0e-6 {
        return (immersion > 0.0 && immersion < depth).then_some((2.0 * half, 0.0));
    }
    let top = immersion / vertical;
    let bed = (immersion - depth) / vertical;
    let low = top.min(bed).max(-half);
    let high = top.max(bed).min(half);
    (high > low).then_some((high - low, high.midpoint(low)))
}
