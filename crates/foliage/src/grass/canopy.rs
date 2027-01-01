//! The far canopy is a view of ordered paint. Only regions with woody
//! species enter the hierarchy. Subsequent grass and erasures mask them.
use super::{forest, Grass, Stroke};
use genos_math::{f32_from_f64, floor_i32, Vec3};
use std::collections::{BTreeMap, HashMap};

type Samples = HashMap<[u32; 3], [Sample; 2]>;

const REGION: f32 = 4096.;
const MIN_SPAN: f32 = 16.;
/// Horizontal handover from individual shrubs to canopy patches.
pub const SHRUB_RADIUS_M: f32 = 640.;
/// Horizontal handover from individual trees to canopy patches.
pub const TREE_RADIUS_M: f32 = 1024.;
const NEAR: [f32; 2] = [SHRUB_RADIUS_M, TREE_RADIUS_M];

/// Approximate footprint of distant painted shrubs or trees, in map metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanopyPatch {
    pub center: [f32; 2],
    pub span: f32,
    pub height: f32,
    /// Painted area fraction weighted by species probability and density.
    pub cover: f32,
    pub tree: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    cover: f32,
    weighted_height: f32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Index {
    // Earliest woody stroke for each occupied region, in brush order.
    regions: BTreeMap<[i32; 2], usize>,
    layers: BTreeMap<usize, [Sample; 2]>,
    terrain: BTreeMap<usize, Vec<[Sample; 2]>>,
}

impl Grass {
    /// Cached [cover, cover × mean height in metres] per shrub and tree layer.
    /// Missing strokes, erasures and grass contribute zero.
    #[must_use]
    pub fn canopy_layers(&self, id: usize) -> [[f32; 2]; 2] {
        self.canopy
            .layers
            .get(&id)
            .copied()
            .unwrap_or_default()
            .map(|s| [s.cover, s.weighted_height])
    }

    pub(super) fn rebuild_canopy(&mut self) {
        self.canopy = Index::default();
        for id in 0..self.strokes.len() {
            if !self.is_plant_layer(id) {
                self.index_canopy(id);
            }
        }
    }

    #[must_use]
    pub fn terrain_canopy_layers(&self, id: usize, layer: usize) -> [[f32; 2]; 2] {
        self.canopy
            .terrain
            .get(&id)
            .and_then(|v| v.get(layer))
            .copied()
            .unwrap_or_default()
            .map(|s| [s.cover, s.weighted_height])
    }

    fn samples(
        &self,
        stroke: Stroke,
        palette: &super::palette::Palette,
        coverage: f32,
    ) -> [Sample; 2] {
        let total = palette.entries().map(|(_, w, _)| f64::from(w)).sum::<f64>();
        let density = f64::from(coverage) * f64::from(stroke.density.min(forest::FULL))
            / f64::from(forest::FULL);
        let [a, b] = stroke.length;
        let mut layers = [Sample::default(); 2];
        for (mesh, weight, [lo, hi]) in palette.entries() {
            if mesh.starts_with("grass:") {
                continue;
            }
            let layer = &mut layers[usize::from(self.is_tree_mesh(mesh))];
            let cover = f32_from_f64(density * f64::from(weight) / total);
            layer.cover += cover;
            layer.weighted_height += cover * a.midpoint(b) * lo.midpoint(hi);
        }
        layers
    }

    pub(super) fn index_canopy(&mut self, id: usize) {
        let stroke = self.strokes[id];
        if stroke.density == 0 || !self.mixes.contains_key(&id) {
            return;
        }
        let terrains = self.terrain_layers(id);
        let layers = if terrains.is_empty() {
            self.samples(stroke, &self.mixes[&id], 1.)
        } else {
            let total = terrains.iter().map(|layer| layer.weight).sum::<f32>();
            let mut mean = [Sample::default(); 2];
            let mut samples = Vec::new();
            for layer in terrains {
                let (palette, density) = layer.planting(super::terrain::Stream::Trees);
                let local = self.samples(stroke, palette, density);
                for (sum, sample) in mean.iter_mut().zip(local) {
                    sum.cover += sample.cover * layer.weight / total;
                    sum.weighted_height += sample.weighted_height * layer.weight / total;
                }
                samples.push(local);
            }
            self.canopy.terrain.insert(id, samples);
            mean
        };
        if layers.iter().all(|s| s.cover == 0.) {
            return;
        }
        self.canopy.layers.insert(id, layers);
        let cell = |v: f32| floor_i32(f64::from(v / REGION));
        let [xs, zs] = stroke
            .center
            .map(|v| cell(v - stroke.radius)..=cell(v + stroke.radius));
        for x in xs {
            for z in zs.clone() {
                self.canopy.regions.entry([x, z]).or_insert(id);
            }
        }
    }

    /// Select world-aligned shrub and tree patches beyond individual meshes.
    /// Distances are horizontal, so climbing never exposes a hole underneath.
    #[must_use]
    pub fn canopy_patches(&self, eye: Vec3, focal_px: f32, horizon: f32) -> Vec<CanopyPatch> {
        self.patches(eye, focal_px, horizon, None)
    }

    /// Snapshot ordered paint for a moving view. Sample values depend only on
    /// the square and the snapshot. Distance and handover stay per view.
    /// Create a new sampler after changing paint, palettes or exclusions.
    pub fn canopy_sampler(
        &self,
    ) -> impl FnMut(Vec3, f32, f32) -> Vec<CanopyPatch> + Send + 'static {
        let field = Self {
            stamps: self.stamps.clone(),
            strokes: self.strokes.clone(),
            polygons: self.polygons.clone(),
            exclusions: self.exclusions.clone(),
            paint: self.paint.clone(),
            canopy: self.canopy.clone(),
            ..Self::default()
        };
        let mut previous = Samples::new();
        let mut next = Samples::new();
        move |eye, focal, horizon| {
            next.clear();
            let patches = field.patches(eye, focal, horizon, Some((&previous, &mut next)));
            std::mem::swap(&mut previous, &mut next);
            patches
        }
    }

    fn patches(
        &self,
        eye: Vec3,
        focal_px: f32,
        horizon: f32,
        cache: Option<(&Samples, &mut Samples)>,
    ) -> Vec<CanopyPatch> {
        if !eye.length_squared().is_finite()
            || !focal_px.is_finite()
            || focal_px <= 0.
            || !horizon.is_finite()
            || horizon <= NEAR[0]
        {
            return vec![];
        }
        let mut view = View {
            field: self,
            cache,
            eye: [eye.x, eye.z],
            horizon,
            // Limit refinement at extreme magnification.
            ratio: (focal_px / 32.).clamp(1., 48.),
            patches: vec![],
        };
        for (&key, &first) in &self.canopy.regions {
            let center = key.map(|i| (f32_from_f64(f64::from(i)) + 0.5) * REGION);
            let square = Square {
                center,
                span: REGION,
            };
            if square.distance(view.eye) > horizon {
                continue;
            }
            let lo = center.map(|v| v - REGION / 2.);
            let hi = center.map(|v| v + REGION / 2.);
            let mut ids: Vec<_> = self
                .paint
                .candidates(lo, hi)
                .filter(|&id| id >= first && square.intersects(self.strokes[id]))
                .collect();
            ids.sort_unstable_by(|a, b| b.cmp(a));
            view.walk(square, &ids);
        }
        view.patches
    }
}

#[derive(Clone, Copy)]
struct Square {
    center: [f32; 2],
    span: f32,
}

impl Square {
    fn distance(self, point: [f32; 2]) -> f32 {
        let [dx, dz]: [f32; 2] =
            std::array::from_fn(|i| ((point[i] - self.center[i]).abs() - self.span / 2.).max(0.));
        dx.hypot(dz)
    }
    fn intersects(self, stroke: Stroke) -> bool {
        self.distance(stroke.center) <= stroke.radius
    }
}

struct View<'a> {
    field: &'a Grass,
    cache: Option<(&'a Samples, &'a mut Samples)>,
    eye: [f32; 2],
    horizon: f32,
    ratio: f32,
    patches: Vec<CanopyPatch>,
}

impl View<'_> {
    fn walk(&mut self, square: Square, ids: &[usize]) {
        let Square {
            center: [x, z],
            span,
        } = square;
        let distance = (x - self.eye[0]).hypot(z - self.eye[1]);
        let reach = span * std::f32::consts::FRAC_1_SQRT_2;
        if distance - reach > self.horizon || distance + reach <= NEAR[0] {
            return;
        }
        // Retain paint order while discarding distant edits in crowded regions.
        let local;
        let ids = if ids.len() > 8 {
            local = ids
                .iter()
                .copied()
                .filter(|&id| square.intersects(self.field.strokes[id]))
                .collect::<Vec<_>>();
            &local[..]
        } else {
            ids
        };
        let mut smallest = f32::INFINITY;
        for &id in ids {
            let stroke = self.field.strokes[id];
            if self.field.canopy.layers.contains_key(&id) && square.intersects(stroke) {
                smallest = smallest.min(stroke.radius);
            }
        }
        if !smallest.is_finite() {
            return;
        }
        // Keep narrow stands visible. Refine the two handovers independently
        // of the projected size so a coarse cell cannot straddle a near ring.
        let at_edge = NEAR.into_iter().any(|r| (distance - r).abs() <= reach);
        // Narrow stands earn one extra level only. Even many tiny discs
        // cannot force every remote region down to the minimum span.
        let target = if span > smallest {
            distance / 2.
        } else {
            distance
        };
        if span > MIN_SPAN && (at_edge || span * self.ratio > target) {
            let d = span / 4.;
            for dx in [-d, d] {
                for dz in [-d, d] {
                    self.walk(
                        Square {
                            center: [x + dx, z + dz],
                            span: span / 2.,
                        },
                        ids,
                    );
                }
            }
        } else if distance <= self.horizon && distance > NEAR[0] {
            let key = [x.to_bits(), z.to_bits(), span.to_bits()];
            let layers = self
                .cache
                .as_ref()
                .and_then(|(previous, _)| previous.get(&key).copied())
                .unwrap_or_else(|| self.sample(square, ids));
            if let Some((_, next)) = &mut self.cache {
                next.insert(key, layers);
            }
            self.emit(square, layers, distance);
        }
    }

    fn sample(&self, square: Square, ids: &[usize]) -> [Sample; 2] {
        let Square {
            center: [x, z],
            span,
        } = square;
        let mut layers = [Sample::default(); 2];
        let d = span / 3.;
        for dx in [-d, 0., d] {
            for dz in [-d, 0., d] {
                let painted = ids
                    .iter()
                    .find(|&&id| self.field.contains_point(id, [x + dx, z + dz]));
                if let Some(values) = painted.and_then(|&id| {
                    if let Some(local) = self.field.canopy.terrain.get(&id) {
                        return local.get(self.field.layer_index(id, [x + dx, z + dz])?);
                    }
                    self.field.canopy.layers.get(&id)
                }) {
                    for (i, (sum, value)) in layers.iter_mut().zip(values).enumerate() {
                        if value.cover > 0.
                            && self.field.exclusions.as_ref().is_some_and(|e| {
                                let height = value.weighted_height / value.cover;
                                e.blocks(
                                    [x + dx, z + dz],
                                    if i == 1 { height * 0.5 } else { height },
                                    true,
                                )
                            })
                        {
                            continue;
                        }
                        sum.cover += value.cover;
                        sum.weighted_height += value.weighted_height;
                    }
                }
            }
        }
        layers
    }

    fn emit(&mut self, square: Square, layers: [Sample; 2], distance: f32) {
        let span = square.span;
        for (i, s) in layers.into_iter().enumerate() {
            if distance > NEAR[i] && s.cover > 0. {
                self.patches.push(CanopyPatch {
                    center: square.center,
                    span,
                    height: s.weighted_height / s.cover,
                    cover: (s.cover / 9.).min(1.),
                    tree: i == 1,
                });
            }
        }
    }
}
