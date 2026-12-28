use super::{Ground, Hull, Mat4, RoadCar, Suspension, Vec3};
use genos_physics::{point::Contact, Body};
use genos_terrain::collision::Hit;
// Distance to the support plane on the side facing the obstacle. Subtract
// translations first, to preserve the small displacements at regional scale.
pub(super) fn closing(start: Mat4, end: Mat4, center: Vec3, half: Vec3, normal: Vec3) -> f32 {
    let reach = |m: Mat4| {
        [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z]
            .into_iter()
            .map(|arm| normal.dot(m.transform_vector(arm)).abs())
            .sum::<f32>()
    };
    normal.dot(start.transform_point(center) - end.transform_point(center))
        + (reach(end) - reach(start))
}

pub(super) fn normal_at(p: Vec3, ground: &Ground<'_>, d: f32) -> Vec3 {
    let slope =
        |axis: Vec3| ground(p - axis * d).unwrap_or(p.y) - ground(p + axis * d).unwrap_or(p.y);
    Vec3::new(slope(Vec3::X), 2. * d, slope(Vec3::Z)).normalize()
}

impl RoadCar {
    pub fn set_guard(&mut self, center: Vec3, half: Vec3) {
        self.guard = Some((center, half));
    }

    pub(super) fn body_boxes(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.bounds.into_iter().chain(self.guard)
    }

    pub(super) fn terrain_contacts(&mut self, body: &mut Body, ground: &Ground<'_>, cg: Vec3) {
        let mut floor = Body::plane(Vec3::Y, 0.);
        let mut rows = Vec::new();
        let mut lift = 0_f32;
        for (center, half) in self.body_boxes() {
            for x in [-half.x, half.x] {
                for y in [-half.y, half.y] {
                    for z in [-half.z, 0., half.z] {
                        let local = center + Vec3::new(x, y, z);
                        let at = self.pose.body.transform_point(local);
                        if let Some(depth) = ground(at).map(|h| h - at.y).filter(|d| *d >= 0.) {
                            lift = lift.max(depth);
                            let arm = body.orientation.rotate(local - cg);
                            rows.push(Contact::new(
                                body,
                                &floor,
                                arm,
                                Vec3::ZERO,
                                normal_at(at, ground, 0.15),
                            ));
                        }
                    }
                }
            }
        }
        if !rows.is_empty() {
            self.translate_body(Vec3::Y * lift);
            for _ in 0..10 {
                for row in &mut rows {
                    row.solve(body, &mut floor);
                }
            }
        }
    }

    pub(super) fn crawling(&self) -> bool {
        self.drive.crawl.is_some() && self.speed.abs() < 4.
    }

    pub(super) fn first_hit(
        &self,
        start: Mat4,
        end: Mat4,
        ride: Option<&Suspension>,
        obstacles: Option<&super::Obstacles>,
    ) -> Option<(Hit, Vec3, Vec3)> {
        let index = obstacles?;
        let r = self.axles.radius;
        let wheels = ride.into_iter().flat_map(|ride| {
            self.axles
                .offsets()
                .into_iter()
                .enumerate()
                .map(move |(i, a)| {
                    (
                        a + Vec3::Y * (r + ride.travel[i]),
                        Vec3::new(0.35 * r, r, r),
                    )
                })
        });
        self.body_boxes()
            .chain(wheels)
            .filter_map(|(center, half)| {
                let hit = index.sweep_with_hulls(
                    Hull::new(start, center, half),
                    Hull::new(end, center, half),
                    &self.parked,
                )?;
                Some((hit, center, half))
            })
            .min_by(|a, b| a.0.time.total_cmp(&b.0.time))
    }

    pub(super) fn solid_contacts(
        &mut self,
        body: &mut Body,
        start: Mat4,
        cg: Vec3,
        ride: &Suspension,
        dt: f32,
        trees: &mut [&mut super::Tree],
        obstacles: Option<&super::Obstacles>,
    ) {
        let Some((centre, size)) = self.bounds else {
            return;
        };
        // At regional coordinates a substep under steady thrust can be
        // smaller than one float unit. Recast a narrow band at the last
        // support, only while closing, to avoid intermittent force spikes.
        let mut held = self
            .handling
            .touch
            .take()
            .filter(|n| body.velocity.dot(*n) < 0.);
        let mut rows = 0;
        while rows < 8 {
            let cached = held.take().and_then(|n| {
                let from = Mat4::from_translation(n * 0.025) * start;
                let to = Mat4::from_translation(-n * 0.003) * self.pose.body;
                self.first_hit(from, to, None, obstacles)
                    .filter(|(hit, _, _)| hit.normal.dot(n) > 0.99)
            });
            let wall = cached.or_else(|| {
                self.first_hit(start, self.pose.body, (!self.crawling()).then_some(ride), obstacles)
            });
            let until = wall.map_or(1., |row| row.0.time);
            let end = self.pose.body;
            if let Some((tree, hit, center, half)) = self.first_tree(start, end, trees, until) {
                let pivot = start
                    .transform_point(cg)
                    .lerp(end.transform_point(cg), hit.time);
                if self.strike_tree(body, tree, hit, pivot, dt) {
                    continue;
                }
                let depth = closing(start, end, center, half, hit.normal).max(0.) * (1. - hit.time);
                self.translate_body(hit.normal * (depth + 0.0002));
                break;
            }
            let (Some(index), Some((hit, center, half))) = (obstacles, wall) else {
                break;
            };
            rows += 1;
            self.hit = Some(hit);
            let n = hit.normal;
            let pivot = start
                .transform_point(cg)
                .lerp(end.transform_point(cg), hit.time);
            let arm = hit.point - pivot;
            let approach = (-body.velocity_at(arm).dot(n)).max(0.);
            let mass = 1. / body.inverse_effective_mass(arm, n);
            let face = body.orientation.rotate(-Vec3::Z).dot(n);
            let response = self
                .impact
                .as_mut()
                .filter(|_| hit.triangle.is_some())
                .map(|d| {
                    d.strike(
                        index,
                        hit,
                        Hull::new(start, centre, size),
                        super::impact::Approach {
                            read_only_world: self.read_only_world,
                            sustained: cached.is_some(),
                            speed: approach,
                            mass,
                            face,
                            dt,
                        },
                    )
                });
            if let Some(fracture) = response.as_ref().filter(|r| r.broken) {
                let before = body.velocity;
                body.apply_impulse(arm, n * fracture.impulse);
                self.translate_body((body.velocity - before) * (dt * (1. - hit.time)));
                continue;
            }
            self.blocked = true;
            self.handling.touch = Some(n);
            let depth = if cached.is_some() {
                let reach = [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z]
                    .into_iter()
                    .map(|a| end.transform_vector(a).dot(n).abs())
                    .sum::<f32>();
                (reach - (end.transform_point(center) - hit.point).dot(n) + 0.0001).max(0.)
            } else {
                closing(start, end, center, half, n).max(0.) * (1. - hit.time) + 0.0002
            };
            self.translate_body(n * depth);
            let mut fixed = Body::plane(n, 0.);
            let mut material = *body;
            if let Some(r) = response {
                material.restitution = r.restitution;
            }
            let mut row = Contact::new(&material, &fixed, arm, Vec3::ZERO, n);
            for _ in 0..5 {
                row.solve(body, &mut fixed);
            }
        }
    }
}
