//! World-locked simulation grids and optional distant samples for diagnostics.
use super::{Batch, Grass, Stroke};
use genos_json::Value;
use genos_math::{f32_from_f64, Vec3};
use std::collections::BTreeMap;

// Side in metres and maximum roots per patch. Larger patches use broader tufts.
// The terrain runtime needs only the first two grids for contact response.
const GRIDS: [(u16, u16); 9] = [
    (1, 248),
    (4, 104),
    (8, 58),
    (16, 48),
    (32, 36),
    (64, 28),
    (128, 24),
    (256, 16),
    (512, 16),
];
const REACH: f32 = 6.0;
const RING: i16 = 8;
const PAD: f32 = 1.4;
const MAX_VERTICAL_SPACING: f32 = 256.;

fn snap(v: Vec3, size: f32) -> Vec3 {
    let axis = |x: f32| (x * 2.0 / size + 0.5).floor() * 0.5 * size;
    Vec3::new(axis(v.x), axis(v.y), axis(v.z))
}

/// The moving part of one painted field. Only exchange windows between
/// copies of the same paint and terrain revision.
pub struct GrassWindow {
    tiles: super::clumps::Tiles,
    batches: BTreeMap<[u32; 3], Batch>,
    focus: Option<Vec3>,
}

impl Grass {
    /// Compare all the grid decisions that depend on the camera position.
    #[must_use]
    pub fn same_window(&self, a: Vec3, b: Vec3) -> bool {
        super::clumps::focus_cell(a) == super::clumps::focus_cell(b)
            && GRIDS.iter().take_while(|&&(side, _)| !self.guides_only || side <= 4)
                .all(|&(side, _)| snap(a, f32::from(side)) == snap(b, f32::from(side)))
    }

    /// Share the immutable tile and root arrays with a camera worker.
    #[must_use]
    pub fn window(&self) -> GrassWindow {
        GrassWindow {
            tiles: self.tiles.clone(),
            batches: self.batches.clone(),
            focus: self.focus,
        }
    }

    /// Move a completed window back to the caller, retaining the brush index.
    #[must_use]
    pub fn take_window(&mut self) -> GrassWindow {
        GrassWindow {
            tiles: std::mem::take(&mut self.tiles),
            batches: std::mem::take(&mut self.batches),
            focus: self.focus.take(),
        }
    }

    /// Keep the latest wind and contact state on overlapping guide patches.
    pub fn install_window(&mut self, mut window: GrassWindow) {
        for (key, patch) in &mut window.batches {
            if let Some(active) = self.batches.get(key) {
                patch.clone_from(active);
            }
        }
        self.tiles = window.tiles;
        self.focus = window.focus;
        self.batches = window.batches;
    }
}

fn crown_radius(size: f32) -> f32 {
    // Limit how far the last grid extrapolates a single terrain slope.
    (size * 0.18).min(56.)
}

impl Grass {
    pub(super) fn reindex(&mut self) {
        self.paint = super::index::Paint::default();
        self.rebuild_canopy();
        for (id, stroke) in self.strokes.iter().copied().enumerate() {
            if !self.is_plant_layer(id) {
                self.paint.insert(id, stroke);
            }
        }
    }

    /// Start a camera-driven field. Painting records discs at any distance.
    #[must_use]
    pub fn landscape(eye: Vec3) -> Self {
        Self {
            focus: Some(eye),
            ..Self::default()
        }
    }

    /// Load the ordered brush data once, then materialise the local window.
    ///
    /// # Errors
    /// Refuses invalid paint or ground data.
    pub fn landscape_from_json(
        value: &Value,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        Self::landscape(eye).read_paint(value, ground)
    }

    /// Terrain scenes use shared clumps at every range. Keep only the
    /// interactive CPU guides and skip distant diagnostic patches.
    #[must_use]
    pub fn terrain(eye: Vec3) -> Self {
        Self {
            guides_only: true,
            ..Self::landscape(eye)
        }
    }

    /// Restore the same brush format with local guide simulation.
    ///
    /// # Errors
    /// Refuses invalid paint or ground data.
    pub fn terrain_from_json(
        value: &Value,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        Self::terrain(eye).read_paint(value, ground)
    }

    /// Load a terrain brush history and route designated meshes to tree physics.
    ///
    /// # Errors
    /// Refuses invalid paint or ground data.
    pub fn terrain_from_json_with_trees(
        value: &Value,
        eye: Vec3,
        ids: Vec<String>,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        let mut field = Self::terrain(eye);
        field.set_tree_meshes(ids);
        field.read_paint(value, ground)
    }

    fn read_paint(
        mut self,
        value: &Value,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<Self, String> {
        let strokes = value
            .get("strokes")
            .and_then(Value::as_array)
            .ok_or("expected grass strokes")?;
        self.exclusions = super::exclusion::Exclusions::read(value)?;
        self.library = super::terrain::Library::read(value)?;
        for (id, value) in strokes.iter().enumerate() {
            let stroke = Stroke::from_json(value)?;
            if value.get("plants").is_some() {
                self.append_plants(value, stroke)?;
                continue;
            }
            self.bind(id, value, stroke)?;
            self.strokes.push(stroke);
            let points = super::zone::parse(value)?;
            if !points.is_empty() {
                self.polygons
                    .insert(id, std::sync::Arc::new(super::zone::Polygon::new(points)));
            }
            if super::parse_litter(value)? {
                self.litter.insert(id);
            }
            let mix = super::parse_mix(value)?;
            if !mix.is_empty() {
                self.mixes.insert(
                    id,
                    super::palette::Palette::new(
                        mix,
                        super::palette::scales(value)?,
                        self.strokes[id].length[1],
                    )?,
                );
            }
        }
        self.reindex();
        self.reproject(ground)?;
        Ok(self)
    }

    #[must_use]
    pub fn guide_count(&self) -> usize {
        self.batches().take_while(|batch| batch.simulated()).count() * 4
    }

    /// Returns true when the renderer needs to bind different roots.
    ///
    /// # Errors
    /// Rejects nonfinite eyes. A standalone field has no moving window.
    pub fn follow(
        &mut self,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32>,
    ) -> Result<bool, String> {
        self.refresh(eye, &ground, None, None)
    }

    /// Follow a camera over a read-only height field. Only newly exposed
    /// clump tiles run concurrently. Commit them in the same order as follow.
    ///
    /// # Errors
    /// Rejects nonfinite eyes and invalid guide data.
    pub fn follow_parallel(
        &mut self,
        eye: Vec3,
        ground: impl Fn(f32, f32) -> Option<f32> + Sync,
    ) -> Result<bool, String> {
        self.refresh_with(eye, &ground, None, None, Some(&ground))
    }

    /// Refresh only patches whose height samples overlap changed terrain.
    /// The two bounds include the sample reach of the widest tuft in a patch.
    ///
    /// # Errors
    /// Propagates a failure to regenerate grass on the new ground.
    pub fn reproject_changed(
        &mut self,
        ground: impl Fn(f32, f32) -> Option<f32>,
        overlaps: impl Fn([f32; 2], [f32; 2]) -> bool,
    ) -> Result<bool, String> {
        if let Some(eye) = self.focus {
            self.refresh(eye, &ground, None, Some(&overlaps))
        } else {
            self.reproject(ground)?;
            Ok(true)
        }
    }

    pub(super) fn refresh(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
    ) -> Result<bool, String> {
        self.refresh_with(eye, ground, edit, dirty, None)
    }

    fn refresh_with(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
        parallel: Option<&super::clumps::SharedGround<'_>>,
    ) -> Result<bool, String> {
        let Some(old) = self.focus else {
            return Ok(false);
        };
        if !eye.length_squared().is_finite() {
            return Err("expected a finite grass eye".into());
        }
        if self.strokes.is_empty() {
            self.focus = Some(eye);
            return Ok(false);
        }
        let mut changed = self.refresh_clumps(eye, ground, edit, dirty, parallel);
        let mut ids = Vec::new();
        for (side, cap) in GRIDS {
            if self.guides_only && side > 4 {
                break;
            }
            let size = f32::from(side);
            let center = snap(eye, size);
            if dirty.is_none() && edit.is_none() && center == snap(old, size) {
                continue;
            }
            let mut next = BTreeMap::new();
            let mut pending = Vec::new();
            let base = [
                (center.x / size).floor() * size,
                (center.z / size).floor() * size,
            ];
            let spread = if side == 1 { 0. } else { crown_radius(size) };
            let range = REACH * size + spread;
            let vertical = (REACH + PAD) * size.min(MAX_VERTICAL_SPACING);
            // Distance to the nearest patch edge, allowing a quarter patch
            // of camera movement on each axis before the next snap.
            let gap = |d: f32| (d.abs() - 0.75 * size).max(0.);
            let tier = u32::from(side);
            let low = base.map(|v| v - f32::from(RING) * size);
            let high = base.map(|v| v + f32::from(RING) * size + size);
            if dirty.is_some_and(|overlaps| {
                !overlaps(low.map(|v| v - spread), high.map(|v| v + spread))
            }) {
                continue;
            }
            for i in -RING..=RING {
                for j in -RING..=RING {
                    let x = base[0] + f32::from(i) * size;
                    let z = base[1] + f32::from(j) * size;
                    let dx = gap(x + size * 0.5 - center.x);
                    let dz = gap(z + size * 0.5 - center.z);
                    let remaining = range * range - dx * dx - dz * dz;
                    if remaining < 0. {
                        continue;
                    }
                    let rise = vertical.min(remaining.sqrt() + PAD * size);
                    let key = [tier, x.to_bits(), z.to_bits()];
                    let touches = |s: &Stroke| {
                        let dx = s.center[0] - s.center[0].clamp(x, x + size);
                        let dz = s.center[1] - s.center[1].clamp(z, z + size);
                        dx * dx + dz * dz <= (s.radius + spread).powi(2)
                    };
                    let prev = self.batches.get(&key);
                    if dirty.is_some_and(|overlaps| {
                        !overlaps(
                            [x - spread, z - spread],
                            [x + size + spread, z + size + spread],
                        )
                    }) {
                        if let Some(batch) = prev {
                            next.insert(key, batch.clone());
                        }
                        continue;
                    }
                    if let Some(batch) =
                        prev.filter(|_| dirty.is_none() && !edit.as_ref().is_some_and(touches))
                    {
                        if in_range(center.y, batch, rise) {
                            next.insert(key, batch.clone());
                        }
                        continue;
                    }
                    ids.clear();
                    let overlaps = self.paint.candidates(
                        [x - spread, z - spread],
                        [x + size + spread, z + size + spread],
                    );
                    ids.extend(overlaps.filter(|&id| touches(&self.strokes[id])));
                    if ids.is_empty() {
                        continue;
                    }
                    ids.sort_unstable();
                    pending.push(GuidePatch {
                        origin: [x, z],
                        rise,
                        paint: ids.iter().map(|&id| self.area(id, self.ground_cover(id))).collect(),
                        batch: Ok(None),
                    });
                }
            }
            build_guides(&mut pending, side, cap, center.y, ground, parallel);
            for patch in pending {
                let Some(mut batch) = patch.batch? else { continue };
                if !in_range(center.y, &batch, patch.rise) {
                    continue;
                }
                let [x, z] = patch.origin.map(f32::to_bits);
                let key = [tier, x, z];
                let previous = self.batches.get(&key);
                if let Some(old) = previous {
                    batch.resume(old);
                }
                batch.spacing = side;
                changed |= previous.is_none_or(|p| !std::ptr::eq(p.roots(), batch.roots()));
                next.insert(key, batch);
            }
            self.batches.retain(|key, _| {
                if key[0] != tier {
                    return true;
                }
                changed |= !next.contains_key(key);
                false
            });
            self.batches.append(&mut next);
        }
        self.focus = Some(eye);
        Ok(changed)
    }
}

struct GuidePatch<'a> {
    origin: [f32; 2],
    rise: f32,
    paint: Vec<super::zone::Area<'a>>,
    batch: Result<Option<Batch>, String>,
}

fn build_guides(
    patches: &mut [GuidePatch<'_>],
    side: u16,
    cap: u16,
    altitude: f32,
    ground: &impl Fn(f32, f32) -> Option<f32>,
    parallel: Option<&super::clumps::SharedGround<'_>>,
) {
    let generate = |chunk: &mut [GuidePatch<'_>], sample: &dyn Fn(f32, f32) -> Option<f32>| {
        for patch in chunk {
            patch.batch = scatter(patch.origin, side, cap, &patch.paint, &sample, altitude, patch.rise);
        }
    };
    let Some(sample) = parallel.filter(|_| patches.len() >= 16) else {
        return generate(patches, ground);
    };
    std::thread::scope(|scope| {
        let width = patches.len().div_ceil(4);
        for (i, chunk) in patches.chunks_mut(width).enumerate().rev() {
            if i == 0 {
                generate(chunk, sample);
            } else {
                scope.spawn(move || generate(chunk, sample));
            }
        }
    });
}

fn in_range(altitude: f32, batch: &Batch, rise: f32) -> bool {
    let corners = batch.corners();
    let low = corners.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let high = corners.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    altitude >= low - rise && altitude <= high + rise
}

fn scatter(
    [x, z]: [f32; 2],
    width_m: u16,
    cap: u16,
    paint: &[super::zone::Area<'_>],
    ground: &impl Fn(f32, f32) -> Option<f32>,
    altitude: f32,
    reach: f32,
) -> Result<Option<Batch>, String> {
    let size = f32::from(width_m);
    let corners = [[x, z], [x + size, z], [x, z + size], [x + size, z + size]];
    let heights = corners.map(|[cx, cz]| ground(cx, cz).filter(|v| v.is_finite()));
    if heights
        .iter()
        .all(|y| y.is_some_and(|v| v < altitude - reach))
        || heights
            .iter()
            .all(|y| y.is_some_and(|v| v > altitude + reach))
    {
        return Ok(None);
    }
    let mut roots = Vec::new();
    let mut footprints = Vec::new();
    // Last stroke wins, including erasures. For each seed the candidate prefix
    // is stable as density changes. Avoid visiting paint hidden by later discs.
    for (index, area_ref) in paint.iter().enumerate().rev() {
        let stroke = area_ref.stroke;
        let candidates = stroke
            .density
            .saturating_mul(u32::from(width_m).pow(2))
            .min(u32::from(cap));
        let area = f32_from_f64(f64::from(stroke.density)) * size * size;
        let width_scale = (area / f32::from(cap)).sqrt().clamp(1., size.min(64.));
        for mut root in stroke.candidates([x, z], size, candidates) {
            let (px, pz) = (root.position.x, root.position.z);
            if !area_ref.contains(px, pz)
                || !area_ref.grows(px, pz)
                || paint[index + 1..]
                    .iter()
                    .any(|later| later.contains(px, pz))
            {
                continue;
            }
            let Some(elevation) = ground(px, pz).filter(|y| y.is_finite()) else {
                continue;
            };
            root.position.y = elevation;
            root.width *= width_scale;
            if width_m > 1 {
                footprints.push(footprint(
                    root.position,
                    size,
                    area_ref,
                    &paint[index + 1..],
                    heights,
                    ground,
                ));
            }
            roots.push(root);
            if roots.len() == usize::from(cap) {
                break;
            }
        }
        if roots.len() == usize::from(cap)
            || area_ref.polygon.is_none() && corners.iter().all(|&[cx, cz]| stroke.contains(cx, cz))
        {
            break;
        }
    }
    let Some(first) = roots.first() else {
        return Ok(None);
    };
    let guides = std::array::from_fn(|i| {
        Vec3::new(
            corners[i][0],
            heights[i].unwrap_or(first.position.y),
            corners[i][1],
        )
    });
    let length = roots.iter().map(|r| r.length).fold(0., f32::max);
    let mut batch = Batch::new(guides, Vec3::Y, length, roots)?;
    batch.footprints = footprints.into();
    Ok(Some(batch))
}

// A long-range tuft covers several metres. Clip its centre scatter to the
// painted area and follow the slope instead of spreading out horizontally
// above a hillside. Only terrain residency changes sample the ground.
fn footprint(
    point: Vec3,
    size: f32,
    stroke: &super::zone::Area<'_>,
    later: &[super::zone::Area<'_>],
    heights: [Option<f32>; 4],
    ground: &impl Fn(f32, f32) -> Option<f32>,
) -> crate::strand::Footprint {
    let reach = crown_radius(size);
    let mut radius = reach.min(stroke.edge_distance(point.x, point.z, reach));
    for s in later {
        radius = radius.min(s.edge_distance(point.x, point.z, radius));
    }
    let slope = if size >= 32. && radius > 0.1 {
        let sample = |dx, dz| ground(point.x + dx, point.z + dz).filter(|v| v.is_finite());
        let r = radius * 0.65;
        if let (Some(x), Some(z)) = (sample(r, 0.), sample(0., r)) {
            [(x - point.y) / r, (z - point.y) / r]
        } else {
            radius = 0.;
            [0.; 2]
        }
    } else {
        let [a, b, c, d] = heights.map(|h| h.unwrap_or(point.y));
        [(b - a + d - c) / (2. * size), (c - a + d - b) / (2. * size)]
    };
    crate::strand::Footprint {
        radius: radius.max(0.),
        slope,
    }
}
