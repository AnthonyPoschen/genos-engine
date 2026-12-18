//! A tree and the rigid scenery compete for the earliest contact. After a
//! fracture, cast the shorter remaining motion again against standing wood.
use super::{Mat4, RoadCar, Vec3};
use genos_foliage::tree::{Impact, Response, SweepBox, Tree};
use genos_terrain::collision::Hit;

#[derive(Clone, Copy)]
pub(super) struct TreeHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub segment: usize,
    pub broken: bool,
    pub impulse: f32,
    pub closing: f32,
}

impl RoadCar {
    pub(super) fn first_tree<'a>(
        &self,
        start: Mat4,
        end: Mat4,
        trees: &'a mut [&mut Tree],
        until: f32,
    ) -> Option<(&'a mut Tree, Impact)> {
        let (center, half) = self.bounds?;
        if trees.is_empty() || start == end {
            return None;
        }
        let a = SweepBox::new(start, center, half);
        let b = SweepBox::new(end, center, half);
        trees
            .iter_mut()
            .filter_map(|tree| {
                let impact = tree.sweep(a, b)?;
                (impact.time <= until).then_some((&mut **tree, impact))
            })
            .min_by(|a, b| a.1.time.total_cmp(&b.1.time))
    }

    /// A broken contact consumes some momentum. The unspent fraction
    /// advances the car during the remaining portion of this substep.
    pub(super) fn strike_tree(
        &mut self,
        body: &mut genos_physics::Body,
        tree: &mut Tree,
        hit: Impact,
        pivot: Vec3,
        dt: f32,
    ) -> bool {
        let arm = hit.point - pivot;
        let velocity = body.velocity_at(arm);
        let mass = body.inverse_effective_mass(arm, hit.normal).recip();
        let result = tree.resolve(hit, velocity, mass);
        let before = body.velocity;
        body.apply_impulse(arm, result.impulse);
        self.record_tree_hit(hit, result, velocity);
        if result.broken {
            self.translate_body((body.velocity - before) * (dt * (1. - hit.time)));
        }
        result.broken
    }

    fn record_tree_hit(&mut self, impact: Impact, resolution: Response, velocity: Vec3) {
        let closing = (-velocity.dot(impact.normal)).max(0.);
        self.hit = Some(Hit {
            point: impact.point,
            normal: impact.normal,
            time: impact.time,
            triangle: None,
        });
        self.blocked |= !resolution.broken;
        // A wheel continuing to drive into the trunk should not erase the
        // initial impact with a succession of tiny support impulses.
        if closing >= 1.5 || resolution.broken || self.tree_hit.is_none() {
            self.tree_hit = Some(TreeHit {
                point: impact.point,
                normal: impact.normal,
                segment: impact.segment,
                broken: resolution.broken,
                impulse: resolution.impulse.length(),
                closing,
            });
        }
    }

    /// Return the fraction of longitudinal travel, outgoing speed and
    /// lateral deflection of a preview that follows the road surface.
    pub(super) fn preview_sweep(
        &mut self,
        mut end: Mat4,
        travel: f32,
        mut speed: f32,
        trees: &mut [&mut Tree],
    ) -> (f32, f32, Vec3) {
        let Some((center, half)) = self.bounds else {
            return (1., speed, Vec3::ZERO);
        };
        let start = self.pose.body;
        let wall_start = super::Hull::new(start, center, half);
        let (forward, right) = self.axes();
        let mass = 4.0 * self.tyres.tyre.reference_n / genos_physics::GRAVITY.y.abs();
        let mut fraction = 1.;
        let mut slide = Vec3::ZERO;
        loop {
            let wall = self.obstacles.as_ref().and_then(|index| {
                index.sweep_with_hulls(
                    wall_start,
                    super::Hull::new(end, center, half),
                    &self.parked,
                )
            });
            let Some((tree, hit)) = self.first_tree(start, end, trees, wall.map_or(1., |h| h.time))
            else {
                if let Some(hit) = wall {
                    self.hit = Some(hit);
                    self.blocked = true;
                    let gap = 0.0001 / travel.abs().max(0.0001);
                    return ((fraction * hit.time - gap).max(0.), 0., slide * hit.time);
                }
                return (fraction, speed, slide);
            };
            let velocity = forward * speed;
            let result = tree.resolve(hit, velocity, mass);
            self.record_tree_hit(hit, result, velocity);
            if speed.abs() < 1.0e-6 {
                return (fraction * hit.time, 0., slide * hit.time);
            }
            let after = velocity + result.impulse / mass;
            let along = (after.dot(forward) / speed).clamp(0., 1.);
            let relative = hit.time + (1. - hit.time) * along;
            let across = right * (after.dot(right) / speed * travel * fraction * (1. - hit.time));
            fraction *= relative;
            slide = slide * relative + across;
            speed *= along;
            if !result.broken {
                return (fraction, speed, slide);
            }
            // Keep looking for a second branch or a wall later in this tick.
            for (col, delta) in [(12, across.x), (13, 0.), (14, across.z)] {
                let origin = start.cols[col];
                end.cols[col] = origin + (end.cols[col] - origin) * relative + delta;
            }
        }
    }
}
