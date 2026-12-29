//! Cache local UV density per resident geometry. A moving actor needs only
//! one projection regardless of how many materials or skin layers it uses.
use super::{
    bounds_distance, calculate, density, frame_views, in_view, Bounds, Camera, Derivatives,
    DrawKind, Frame, FrameDemand, HashMap, Hit, World,
};
use crate::pack::{Pack, PackedDraw};
use genos_load::Streamer;
use std::sync::{Arc, Weak};

pub(super) const LARGE_VIEW: usize = 8192;

type Missing<'a> = HashMap<u64, (&'a [[f32; 3]], &'a [[f32; 2]])>;

// Unadmitted placements have no packed geometry key. Weak references keep
// both addresses unique without retaining the underlying vertex buffers.
struct SharedChart {
    vertices: Weak<Vec<[f32; 3]>>,
    uv: Weak<Vec<[f32; 2]>>,
    density: Option<f32>,
    seen: u64,
}

#[derive(Default)]
pub(crate) struct DemandCache {
    pub(super) finest: [Option<usize>; 2],
    reference: bool,
    validate: bool,
    densities: HashMap<u64, (Option<f32>, u64)>,
    groups: HashMap<usize, Group>,
    charts: HashMap<(usize, usize), SharedChart>,
    tick: u64,
    world: u64,
    hits: usize,
    misses: usize,
}

struct Group {
    bounds: Bounds,
    seen: u64,
    pixels: f32,
    pending: Option<u64>,
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    let mut result = a;
    for i in 0..3 {
        let low = (a.center[i] - a.half[i]).min(b.center[i] - b.half[i]);
        let high = (a.center[i] + a.half[i]).max(b.center[i] + b.half[i]);
        result.center[i] = low.midpoint(high);
        result.half[i] = (high - low) * 0.5;
    }
    result
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// Square root of the largest absolute row sum of the Gram matrix bounds
// the maximum stretch, including nonuniform scale and shear.
fn stretch(pose: &[f32; 16]) -> f32 {
    let axes = [0, 4, 8].map(|i| [pose[i], pose[i + 1], pose[i + 2]]);
    axes.iter()
        .map(|a| axes.iter().map(|b| dot(*a, *b).abs()).sum::<f32>())
        .fold(0., f32::max)
        .sqrt()
}

fn pixels_per_metre(bounds: Bounds, matrix: &[f32; 16], viewport: [f32; 2]) -> f32 {
    let row = |i: usize| [matrix[i], matrix[i + 4], matrix[i + 8]];
    let radius = |axis: [f32; 3]| dot(axis.map(f32::abs), bounds.half);
    let center = |i: usize| dot(row(i), bounds.center) + matrix[i + 12];
    let near = center(3) - radius(row(3));
    if near <= 0.001 {
        return 1.0e10;
    }
    // Bound the screen derivative over the whole box, including the
    // perspective term near the edges of the screen. The spectral norm
    // of the two rows is convex in x/w and y/w, so test the four extremes.
    let range = |i: usize| {
        let c = center(i);
        let r = radius(row(i));
        [(c - r).min(0.) / near, (c + r).max(0.) / near]
    };
    let gradient = |i: usize, ndc: f32| {
        std::array::from_fn(|j| (row(i)[j] - ndc * row(3)[j]) * viewport[i] * 0.5)
    };
    let mut max_sq = 0.0f32;
    for u in range(0) {
        let x = gradient(0, u);
        for v in range(1) {
            let y = gradient(1, v);
            max_sq = max_sq.max(dot(x, x).max(dot(y, y)) + dot(x, y).abs());
        }
    }
    // At 8 km and beyond f32 world coordinates round to millimetres.
    // Very short projected edges in the reference can cross a mip boundary.
    // Reserve one extra level there, including during a camera flight.
    let guard = if bounds.center.iter().any(|v| v.abs() >= 8192.) {
        2.
    } else {
        1.
    };
    max_sq.sqrt() * 1.01 * guard / near
}

impl DemandCache {
    pub(crate) fn empty_peer(&self) -> Self {
        Self {
            reference: self.reference,
            validate: self.validate,
            ..Self::default()
        }
    }

    pub(crate) fn new(args: &[&str], mirror: Option<&str>) -> Self {
        let mode = args.windows(2).rev().find(|pair| pair[0] == "--mip-mode")
            .map(|pair| pair[1]).or(mirror);
        Self {
            reference: mode == Some("reference"),
            validate: mode == Some("validate"),
            ..Self::default()
        }
    }

    // Rebuild the queue from this view. Upgrades and new objects always
    // run immediately. Only reductions can wait for a later frame.
    fn schedule(&mut self, matrix: &[f32; 16], viewport: [f32; 2]) {
        let tick = self.tick;
        self.groups.retain(|_, g| g.seen == tick);
        let mut queue = Vec::new();
        for (&id, g) in &mut self.groups {
            let pixels = pixels_per_metre(g.bounds, matrix, viewport);
            if pixels >= g.pixels {
                g.pixels = pixels;
                g.pending = None;
            } else {
                let since = *g.pending.get_or_insert(tick);
                let area = pixels * g.bounds.half.into_iter().fold(0., f32::max);
                queue.push((id, since, area, pixels));
            }
        }
        queue.sort_unstable_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| b.2.total_cmp(&a.2))
                .then(a.0.cmp(&b.0))
        });
        let budget = self.groups.len().div_ceil(4);
        for (id, _, _, pixels) in queue.into_iter().take(budget) {
            if let Some(g) = self.groups.get_mut(&id) {
                g.pixels = pixels;
                g.pending = None;
            }
        }
    }

    pub(super) fn begin(&mut self, world: &World) {
        if self.world != world.identity() {
            *self = Self {
                world: world.identity(),
                reference: self.reference,
                validate: self.validate,
                ..Self::default()
            };
        }
        self.hits = 0;
        self.misses = 0;
    }

    pub(super) fn recheck(&self, frame: &mut Frame<'_>, pack: &Pack) {
        for index in self.finest.into_iter().flatten() {
            // Admission retains object order. Check the current draw key so
            // a replaced object never inherits its predecessor's UV density.
            let Ok(at) = pack.draw_object.binary_search(&index) else { continue };
            let PackedDraw::Shape { key, model, .. } = &pack.draws[at] else { continue };
            let Some((Some(density), _)) = self.densities.get(key) else { continue };
            let object = &frame.world.objects[index];
            if object.hidden || !in_view(frame.view_proj, object.bounds) {
                continue;
            }
            // The single part can prove full detail without projecting the
            // rest of its group. A miss falls back to the group calculation.
            let pixels = pixels_per_metre(object.bounds, frame.view_proj, frame.viewport);
            Self::project(frame, index, *density, pixels * stretch(model));
        }
    }

    pub(super) fn prepare(&mut self, frame: &mut Frame<'_>, pack: &Pack) {
        // Age geometry only on scans. Otherwise a long run of mip-zero
        // proofs would evict the whole scene before the next turn.
        self.tick = self.tick.wrapping_add(1);
        if self.tick.is_multiple_of(120) {
            self.charts.retain(|_, chart| {
                chart.vertices.strong_count() > 0 && chart.uv.strong_count() > 0
                    && self.tick.wrapping_sub(chart.seen) <= 240
            });
            self.densities
                .retain(|_, (_, seen)| self.tick.wrapping_sub(*seen) <= 240);
        }
        let mut draws = Vec::new();
        let mut missing = HashMap::new();
        for (&index, draw) in pack.draw_object.iter().zip(&pack.draws) {
            let PackedDraw::Shape { key, model, .. } = draw else {
                continue;
            };
            let Some(object) = frame.world.objects.get(index) else {
                continue;
            };
            // Projecting a triangle or quad directly costs less than building
            // a group. This also handles billboards with loose culling bounds.
            if matches!(&object.kind,DrawKind::Mesh{vertices,..} if vertices.len()<=6) {
                continue;
            }
            let (vertices, uv, slot) = match &object.kind {
                DrawKind::Mesh {
                    vertices,
                    texcoords,
                    surface,
                    ..
                } => (&vertices[..], &texcoords[..], *surface),
                DrawKind::SkinnedMesh {
                    vertices,
                    texcoords,
                    surface,
                    ..
                } => (&vertices[..], &texcoords[..], *surface),
                DrawKind::Terrain { .. }
                | DrawKind::Fixed(_)
                | DrawKind::Particles { .. }
                | DrawKind::Shader { .. } => continue,
            };
            if object.hidden
                || uv.len() != vertices.len()
                || uv.is_empty()
                || !in_view(frame.view_proj, object.bounds)
            {
                continue;
            }
            if slot
                .and_then(|s| frame.world.surfaces.get(s))
                .is_some_and(|s| s.material_flags & crate::MAT_TERRAIN != 0)
            {
                continue;
            }
            let id = frame.world.texture_group(index);
            let g = self.groups.entry(id).or_insert(Group {
                bounds: object.bounds,
                seen: 0,
                pixels: 0.,
                pending: None,
            });
            g.bounds = if g.seen == self.tick {
                union(g.bounds, object.bounds)
            } else {
                object.bounds
            };
            g.seen = self.tick;
            if let Some((_, seen)) = self.densities.get_mut(key) {
                *seen = self.tick;
            } else {
                missing.entry(*key).or_insert((vertices, uv));
            }
            draws.push((index, id, *key, stretch(model)));
        }
        self.misses = missing.len();
        self.build(frame, missing);
        for (index, id, key, scale) in draws {
            let Some(density) = self.densities[&key].0 else {
                continue;
            };
            if Self::project(frame, index, density, self.groups[&id].pixels * scale) {
                self.hits += 1;
            }
        }
    }

    pub(super) fn unpacked(&mut self, frame: &mut Frame<'_>, index: usize) -> bool {
        let item = &frame.world.objects[index];
        let DrawKind::Mesh { vertices, texcoords, pose, .. } = &item.kind else {
            return false;
        };
        let key = (Arc::as_ptr(vertices).addr(), Arc::as_ptr(texcoords).addr());
        let chart = self.charts.entry(key).or_insert_with(|| SharedChart {
            vertices: Arc::downgrade(vertices),
            uv: Arc::downgrade(texcoords),
            density: density::uv_per_metre(vertices, texcoords),
            seen: self.tick,
        });
        chart.seen = self.tick;
        let Some(density) = chart.density else { return false };
        let pixels = pixels_per_metre(item.bounds, frame.view_proj, frame.viewport);
        Self::project(frame, index, density, pixels * stretch(pose))
    }

    fn project(frame: &mut Frame<'_>, index: usize, density: f32, pixels: f32) -> bool {
        let step = (density / pixels).clamp(1.0e-12, 1.0e10);
        if !step.is_finite() {
            return false;
        }
        frame.hits.insert(index, Hit {
            projected: true,
            distance: bounds_distance(frame.world.objects[index].bounds, frame.eye),
            visible: true,
            derivatives: Some(Derivatives {
                dudx: step,
                dvdx: 0.,
                dudy: 0.,
                dvdy: step,
            }),
        });
        true
    }

    fn build(&mut self, frame: &Frame<'_>, missing: Missing<'_>) {
        // Keyed by the same bind geometry and UV data used for upload.
        // Process each new shape once, even if hundreds of actors share it.
        let mut jobs: Vec<_> = missing
            .into_iter()
            .map(|(key, (v, uv))| (key, v, uv, None))
            .collect();
        if jobs.is_empty() {
            self.schedule(frame.view_proj, frame.viewport);
        } else {
            let size = jobs.len().div_ceil(8);
            std::thread::scope(|scope| {
                for chunk in jobs.chunks_mut(size) {
                    scope.spawn(|| {
                        for (_, v, uv, value) in chunk {
                            *value = density::uv_per_metre(v, uv);
                        }
                    });
                }
                self.schedule(frame.view_proj, frame.viewport);
            });
            for (key, _, _, value) in jobs {
                self.densities.insert(key, (value, self.tick));
            }
        }
    }

    pub(crate) fn views(
        &mut self,
        world: &World,
        camera: &Camera,
        (size, matrix): ([u32; 2], &[f32; 16]),
        lens: Option<(&[f32; 16], f32)>,
        (pack, readback): (&Pack, bool),
        streamer: &Streamer,
    ) -> FrameDemand {
        let reference = || frame_views(world, camera, size[0], size[1], matrix, lens);
        if self.reference {
            return reference();
        }
        let fast = !readback && !self.validate && world.objects.len() > LARGE_VIEW;
        let demand = calculate(world, camera, size, matrix, lens, Some((self, pack)), fast.then_some(streamer));
        // A full scan can find a fine chart outside the nearest group.
        // Remember only the object index. Recompute its demand next frame.
        if fast {
            let mut best = [f32::INFINITY; 2];
            for part in &demand.parts {
                if !part.visible || part.texture >= best.len() {
                    continue;
                }
                if let Some(d) = part.derivatives {
                    let step = super::footprint(d);
                    if step > 0. && step < best[part.texture] {
                        best[part.texture] = step;
                        self.finest[part.texture] = Some(part.object);
                    }
                }
            }
        }
        if self.validate {
            let old = reference();
            assert_eq!(old.parts.len(), demand.parts.len());
            assert_eq!(old.views.len(), demand.views.len());
            let mut compared = 0;
            let mut coarser = 0;
            let mut finer = 0;
            let mut close = 0;
            let mut close_losses = 0;
            let mip = |index, d: Option<Derivatives>| {
                d.and_then(|d| streamer.wanted_for(index, d))
                    .unwrap_or(u32::MAX)
            };
            for (a, b) in old.parts.iter().zip(&demand.parts) {
                assert_eq!(
                    (a.object, a.texture, a.visible),
                    (b.object, b.texture, b.visible)
                );
                if !a.visible || a.derivatives.is_none() {
                    continue;
                }
                compared += 1;
                let nearby = bounds_distance(
                    world.objects[a.object].bounds,
                    [camera.position.x, camera.position.y, camera.position.z],
                ) <= 12.;
                if nearby {
                    close += 1;
                }
                let before = mip(a.texture, a.derivatives);
                let after = mip(b.texture, b.derivatives);
                if after > before && coarser == 0 {
                    eprintln!("mip_loss object={} before={before} after={after} nearby={nearby} bounds={:?}",a.object,world.objects[a.object].bounds);
                }
                coarser += usize::from(after > before);
                close_losses += usize::from(nearby && after > before);
                finer += usize::from(after < before);
            }
            let lost = old
                .views
                .iter()
                .zip(&demand.views)
                .filter(|(a, b)| {
                    a.visible && mip(a.index, a.derivatives) < mip(b.index, b.derivatives)
                })
                .count();
            eprintln!("mip_check frame={} groups={} fast={} built={} compared={compared} close={close} coarser={coarser} close_losses={close_losses} finer={finer} atlas_losses={lost}",self.tick,self.groups.len(),self.hits,self.misses);
        }
        demand
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{identity_pose, MaterialAtlas, Object, Surface};
    use genos_scene::{Floor, Scene, Vec3};

    #[test]
    fn explicit_mip_mode_overrides_the_environment() {
        let mirror = Some("reference");
        assert!(DemandCache::new(&[], mirror).reference);
        let estimate = DemandCache::new(&["--mip-mode", "estimate"], mirror);
        assert!(!estimate.reference && !estimate.validate);
        let check = DemandCache::new(&["--mip-mode", "validate"], mirror);
        assert!(!check.reference && check.validate);
    }

    #[test]
    fn queue_discards_departures_promotes_approaches_and_drains() {
        let mut cache = DemandCache {
            tick: 1,
            ..Default::default()
        };
        for i in 0..9_u16 {
            cache.groups.insert(
                usize::from(i),
                Group {
                    bounds: Bounds {
                        center: [0.; 3],
                        half: [f32::from(i); 3],
                    },
                    seen: u64::from(i != 0),
                    pixels: 1000.,
                    pending: None,
                },
            );
        }
        let matrix = identity_pose();
        cache.schedule(&matrix, [100.; 2]);
        assert_eq!(cache.groups.len(), 8);
        assert!(cache.groups[&8].pixels < 100.);
        assert!(cache.groups[&1].pending.is_some());
        for t in 2..=4 {
            cache.tick = t;
            for g in cache.groups.values_mut() {
                g.seen = t;
            }
            cache.schedule(&matrix, [100.; 2]);
        }
        assert!(cache.groups.values().all(|g| g.pixels < 100.));
        cache.schedule(&matrix, [1000.; 2]);
        assert!(cache.groups.values().all(|g| g.pixels >= 500.));
    }

    fn two_charts() -> (World, usize) {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.; 3],
        }));
        world.color_atlas = MaterialAtlas::from_rgba(32, 32, vec![255; 32 * 32 * 4]);
        world.surfaces.push(Surface {
            color: [0, 0, 16, 32],
            ..Default::default()
        });
        let first = world.objects.len();
        for scale in [1., 0.25] {
            world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds {
                    center: [0., 0., 0.5],
                    half: [0.5, 0.5, 0.1],
                },
                kind: DrawKind::Mesh {
                    vertices: [[0., 0., 0.5], [0.5, 0., 0.5], [0., 0.5, 0.5]].repeat(3).into(),
                    texcoords: [[0., 0.], [scale, 0.], [0., scale]].repeat(3).into(),
                    surface: Some(0),
                    normals: Default::default(),
                    colors: Default::default(),
                    pose: identity_pose(),
                    color: [1.; 3],
                    emission: [0.; 3],
                },
            });
        }
        (world, first)
    }

    #[test]
    #[expect(clippy::expect_used, reason = "visible charts must produce derivatives")]
    fn unadmitted_placements_track_scale_and_local_edits() {
        let (mut world, first) = two_charts();
        let camera = Camera::new(0., 0., 0.);
        let matrix = identity_pose();
        let mut pack = crate::pack::pack_frame(
            &world, &matrix, [0.; 3], &mut crate::budget::FrameMemory::default(),
        );
        pack.draw_object.clear();
        pack.draws.clear();
        world.objects[first + 1] = world.objects[first].clone();
        if let DrawKind::Mesh { pose, .. } = &mut world.objects[first + 1].kind {
            pose[0] = 0.5;
            pose[5] = 0.5;
            pose[10] = 0.5;
        }
        let mut cache = DemandCache::default();
        let mut sample = |world: &World| {
            let estimated = calculate(
                world, &camera, [64, 64], &matrix, None, Some((&mut cache, &pack)), None,
            );
            let exact = frame_views(world, &camera, 64, 64, &matrix, None);
            let rho = |p: &super::super::PartDemand| {
                genos_load::texel_rho(32, 32, p.derivatives.expect("visible"))
            };
            for (a, b) in estimated.parts.iter().zip(&exact.parts) {
                assert!(rho(a) <= rho(b));
            }
            [rho(&estimated.parts[0]), rho(&estimated.parts[1])]
        };
        let [base, smaller] = sample(&world);
        assert!((smaller - base * 2.).abs() < 1e-5);
        if let DrawKind::Mesh { texcoords, .. } = &mut world.objects[first + 1].kind {
            for coord in Arc::make_mut(texcoords) {
                *coord = coord.map(|v| v * 0.25);
            }
        }
        let [unchanged, edited] = sample(&world);
        assert_eq!(base, unchanged);
        assert!((edited - smaller * 0.25).abs() < 1e-5);
        if let DrawKind::Mesh { vertices, .. } = &mut world.objects[first + 1].kind {
            for vertex in Arc::make_mut(vertices) {
                vertex[0] *= 0.5;
                vertex[1] *= 0.5;
            }
        }
        let [_, resized] = sample(&world);
        assert!((resized - edited * 2.).abs() < 1e-5);
    }

    #[test]
    #[expect(clippy::expect_used, reason = "the fixture requires a valid group and projected derivatives")]
    fn grouped_materials_share_projection_keep_distinct_uv_scales_and_respond_to_zoom() {
        let (mut world, first) = two_charts();
        world.set_texture_group(first..first + 2, first).expect("valid texture group");
        let camera = Camera::new(0., 0., 0.);
        let matrix = identity_pose();
        let pack = crate::pack::pack_frame(
            &world,
            &matrix,
            [0.; 3],
            &mut crate::budget::FrameMemory::default(),
        );
        let mut cache = DemandCache::default();
        let base = calculate(
            &world,
            &camera,
            [8, 8],
            &matrix,
            None,
            Some((&mut cache, &pack)),
            None,
        );
        assert_eq!((cache.groups.len(), cache.hits, cache.misses), (1, 2, 2));
        let detail = |part: &super::super::PartDemand| {
            genos_load::texel_rho(32, 32, part.derivatives.expect("visible part has derivatives"))
        };
        assert!(detail(&base.parts[1]) < detail(&base.parts[0]));
        let scoped = calculate(
            &world,
            &camera,
            [8, 8],
            &matrix,
            Some((&matrix, 4.)),
            Some((&mut cache, &pack)),
            None,
        );
        assert_eq!(cache.misses, 0);
        let old = frame_views(&world, &camera, 8, 8, &matrix, Some((&matrix, 4.)));
        for ((new, reference), plain) in scoped.parts.iter().zip(&old.parts).zip(&base.parts) {
            assert!(detail(new) <= detail(reference));
            assert!((detail(new) * 4. - detail(plain)).abs() < 0.0001);
        }
        world.objects[first].hidden = true;
        let hidden = calculate(
            &world,
            &camera,
            [8, 8],
            &matrix,
            None,
            Some((&mut cache, &pack)),
            None,
        );
        assert!(!hidden.parts[0].visible);
        assert!(hidden.parts[1].visible);
        // Fully resident and magnified. The visible group alone proves
        // full detail. Missing mips must still take the full priority scan.
        for levels in [&[4096_u64][..], &[4096, 1024][..]] {
            let mut streamer = Streamer::new(0, 0., 0);
            streamer.add_texture(32, 32, levels);
            let demand = calculate(
                &world,
                &camera,
                [1024, 1024],
                &matrix,
                None,
                Some((&mut cache, &pack)),
                Some(&streamer),
            );
            assert_eq!(demand.parts.len(), levels.len());
            let d = demand.views[0].derivatives.expect("visible atlas");
            assert_eq!(streamer.wanted_for(0, d), Some(0));
            let warm = calculate(
                &world,
                &camera,
                [1024, 1024],
                &matrix,
                Some((&matrix, 4.)),
                Some((&mut cache, &pack)),
                Some(&streamer),
            );
            let zoomed = warm.views[0].derivatives.expect("visible atlas through lens");
            assert!((zoomed.dudx * 4. - d.dudx).abs() < 1.0e-6);
            // Reuse the same world and renderer. A turn can invalidate the
            // winner even when the geometry and atlas stay resident.
            let mut away = matrix;
            away[12] = 4.;
            let turned = calculate(
                &world,
                &camera,
                [1024, 1024],
                &away,
                None,
                Some((&mut cache, &pack)),
                Some(&streamer),
            );
            assert!(!turned.views[0].visible);
            assert!(turned.views[0].derivatives.is_none());
        }
    }
}
