//! Stable clump placements for immutable, wind-driven plant meshes.
mod scatter;
mod shrubs;
use super::{mix, terrain::Stream, Grass, Stroke};
use genos_math::{floor_i32, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Clump {
    pub root: Vec3,
    pub height: f32,
    pub yaw: f32,
    pub variant: u8,
    pub mesh: Option<Arc<str>>,
}

impl Clump {
    fn seeded(root: Vec3, mesh: Option<Arc<str>>, height: f32, form: u8, hash: u32) -> Self {
        Self {
            root,
            mesh,
            height,
            yaw: f32::from(u16::try_from(hash >> 16).unwrap_or_default()) * std::f32::consts::TAU
                / 65536.,
            variant: form * 8 + hash.to_le_bytes()[0] % 8,
        }
    }
}

// Horizontal radius in plant heights, including maximum wind excursion.
// Checked against every rendered tuft variant in genos-render.
const RADII: [f32; 4] = [3.6, 2.8, 14., 3.65];

impl Clump {
    /// Conservative horizontal footprint for a built-in tuft at any yaw.
    #[must_use]
    pub fn grass_radius(&self) -> Option<f32> {
        if self.mesh.as_deref().is_some_and(shrubs::woody) {
            return None;
        }
        RADII
            .get(usize::from(self.variant / 8))
            .map(|r| self.height * r)
    }
}

fn candidate_count(stroke: Stroke, cap: u32) -> u32 {
    let full = if stroke.length[1] < MOWN { 110 } else { 225 };
    (stroke.density.min(full) * cap).div_ceil(full)
}

const TILE: f32 = 16.;
// Every streamed square encloses its tier's largest visibility sphere.
// Its border must never determine where a visible tuft disappears.
const MOWN: f32 = 0.35;
const INFILL: u8 = 3;
const DETAIL: u8 = 4;
const FOCUS_STEP: f32 = 2.;

pub(super) fn focus_cell(eye: Vec3) -> [i32; 3] {
    [eye.x, eye.y, eye.z].map(|v| floor_i32(f64::from(v / FOCUS_STEP)))
}
const LEVELS: [(f32, i16, u32); 5] = [
    (TILE, 9, 512),
    (64., 10, 384),
    (256., 16, 128),
    (4., 11, 256),
    (4., 5, 256),
];

// Two independent world-space ranks stagger entry and exit. Adjacent tiers
// overlap, so a whole ring never swaps to a coarser mesh in a single frame.
fn visible(eye: Vec3, tier: u8, tuft: &Clump, focal_px: f32) -> bool {
    let d2 = (eye - tuft.root).length_squared();
    let hash = mix(tuft.root.x.to_bits() ^ mix(tuft.root.z.to_bits()));
    let rank = |bits: u32| f32::from_bits(1_f32.to_bits() | (bits >> 9)) - 1.;
    // Use the earliest of two uniform retirement distances.
    // Survival then declines quadratically, without a sudden
    // mass of departures at the start of the fade.
    let t = rank(hash);
    let end_rank = t.min(rank(hash.rotate_left(16)));
    if tier == 2 {
        // Only distant grass fans retire into the continuous ground layer.
        let pixels = 0.02 + 0.12 * rank(mix(hash ^ 0xa1da_9c77));
        if (tuft.height * focal_px).powi(2) < d2 * pixels * pixels {
            return false;
        }
    }
    let (inner, outer) = match tier {
        // Keep every nearby crown while Nanite folds blades into simpler fans.
        INFILL => (0., 24. + 20. * t),
        DETAIL => (0., 10. + 10. * t),
        0 => (0., 45. + 99. * end_rank),
        1 => (
            52. + 76. * rank(mix(hash)),
            176. + 464. * if tuft.height >= 0.7 { t } else { end_rank },
        ),
        _ => {
            // Large fans overlap under perspective on the opposite slope.
            // Thin the broadest tufts earlier while keeping scattered ridge cover.
            let end = if tuft.height < MOWN {
                2048.
            } else if tuft.height >= 0.7 && rank(mix(hash ^ 0x9cab_3811)) < 0.41 {
                1650.
            } else {
                4096.
            };
            (
                260. + 300. * rank(mix(hash)),
                640. + (end - 640.) * end_rank,
            )
        }
    };
    if !(d2 >= inner * inner && d2 < outer * outer) {
        return false;
    }
    if tier == 1 && d2 > 128. * 128. && tuft.height >= MOWN {
        let removal = 128. + 64. * rank(mix(hash ^ 0xc028_7a21));
        if d2 > removal * removal && rank(mix(hash ^ 0x6527_8391)) > 0.16
            && super::meadow::noise(tuft.root.x / 32., tuft.root.z / 32.) < -0.08
        {
            return false;
        }
    }
    true
}

fn dense_bundle(mesh: &str) -> bool {
    super::GrassBundle::parse(mesh).is_some_and(|bundle| bundle.dense)
}

fn short_grass(mesh: &str, max_scale: f32, max_length: f32) -> bool {
    dense_bundle(mesh) || (mesh.starts_with("grass:") && max_scale * max_length < MOWN)
}

impl super::TerrainLayer {
    #[must_use]
    pub fn has_short_grass(&self, stroke: &Stroke) -> bool {
        let (palette, density) = self.planting(Stream::Ground);
        density > 0.
            && (stroke.length[1] < MOWN
                || palette
                    .entries()
                    .any(|(mesh, _, scale)| short_grass(mesh, scale[1], stroke.length[1])))
    }
}

type Key = [i32; 2];

pub(super) type SharedGround<'a> = dyn Fn(f32, f32) -> Option<f32> + Sync + 'a;

struct PendingTile {
    key: (u8, Key),
    origin: [f32; 2],
    bounds: [[f32; 2]; 2],
    tile: Arc<[Clump]>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Tiles {
    close: Option<[i32; 3]>,
    revision: u64,
    shrubs: Arc<Vec<Clump>>,
    scatter: scatter::Scatter,
    entries: BTreeMap<(u8, Key), Arc<[Clump]>>,
}

impl Grass {
    #[must_use]
    pub fn is_landscape(&self) -> bool {
        self.focus.is_some()
    }

    /// Changes only when the placement data changes within this field.
    #[must_use]
    pub fn clump_revision(&self) -> u64 {
        self.tiles.revision
    }

    pub fn clumps(&self) -> impl Iterator<Item = Clump> + '_ {
        self.clumps_for_view(624.)
    }

    /// Resolve distant fan detail against the viewport focal length in pixels.
    pub fn clumps_for_view(&self, focal_px: f32) -> impl Iterator<Item = Clump> + '_ {
        self.visible_clumps(focal_px).cloned()
    }

    /// Borrow the current view's clumps in draw order without cloning mesh handles.
    pub fn visible_clumps(&self, focal_px: f32) -> impl Iterator<Item = &Clump> {
        self.visible_tiles(focal_px, false)
            .chain(self.tiles.shrubs.iter().filter(|c| c.root.y.is_finite()))
    }

    pub fn details(&self) -> impl Iterator<Item = Clump> + '_ {
        self.visible_tiles(0., true).cloned().chain(self.scattered_details())
    }

    fn visible_tiles(&self, focal_px: f32, detail: bool) -> impl Iterator<Item = &Clump> {
        let [x, y, z] = self
            .tiles
            .close
            .unwrap_or_default()
            .map(|v| genos_math::f32_from_f64((f64::from(v) + 0.5) * f64::from(FOCUS_STEP)));
        let eye = Vec3::new(x, y, z);
        self.tiles
            .entries
            .iter()
            .filter(move |((tier, _), _)| (*tier == DETAIL) == detail)
            .flat_map(move |(&(tier, _), tile)| {
                tile.iter().filter(move |tuft| visible(eye, tier, tuft, focal_px))
            })
    }

    // Keep the root fixed. The fraction of nearby samples on a bank controls
    // how many of its stones reach this point, even across a narrow inlet.
    fn detail_at(&self, id: usize, point: [f32; 2], hash: u32) -> Option<&super::terrain::Detail> {
        let layers = self.terrain_layers(id);
        let local = self.layer_index(id, point)?;
        let own = layers[local].detail.as_ref();
        if own.is_some_and(|d| d.spread > 0.) {
            return own;
        }
        self.nearby_detail(id, point, hash).or(own)
    }

    fn nearby_detail(
        &self,
        id: usize,
        point: [f32; 2],
        hash: u32,
    ) -> Option<&super::terrain::Detail> {
        for (index, layer) in self.terrain_layers(id).iter().enumerate() {
            let Some(detail) = layer
                .detail
                .as_ref()
                .filter(|d| d.spread > 0. && d.density > 0.)
            else {
                continue;
            };
            let seed = hash ^ layer.seed;
            let radius = detail.spread * super::meadow::random(seed);
            let (x, z) =
                (std::f32::consts::TAU * super::meadow::random(seed ^ 0x731a_b895)).sin_cos();
            let sample = [point[0] + radius * x, point[1] + radius * z];
            if self.layer_index(id, sample) == Some(index) && self.contains_point(id, sample) {
                return Some(detail);
            }
        }
        None
    }

    fn ground_mesh(
        &self,
        id: usize,
        tier: u8,
        stream: Stream,
        point: [f32; 2],
        hash: u32,
        length: f32,
    ) -> Option<(Option<Arc<str>>, f32, u8)> {
        let layers = self.terrain_layers(id);
        if tier == DETAIL {
            let detail = self.detail_at(id, point, hash)?;
            if super::meadow::random(hash ^ 0x795b_23f0) * 16. >= detail.density {
                return None;
            }
            let (mesh, height) = detail.palette.pick(mix(hash))?;
            return Some((Some(mesh), height, tier));
        }
        let palette = if layers.is_empty() {
            self.mixes.get(&id)
        } else {
            Some(super::terrain::planted(layers, point, hash, stream)?)
        };
        let max_length = self.strokes[id].length[1];
        let choice = palette.and_then(|p| p.pick_with_max(mix(hash)));
        let short = max_length < MOWN
            || choice.as_ref().is_some_and(|(mesh, _, high)| {
                if layers.is_empty() {
                    dense_bundle(mesh)
                } else {
                    short_grass(mesh, *high, max_length)
                }
            });
        if tier == INFILL && !short {
            return None;
        }
        let form = if tier == 0 && short { INFILL } else { tier };
        match choice {
            Some((mesh, _, _)) if self.is_tree_mesh(&mesh) => None,
            Some((mesh, mut scale, _)) => {
                if form == INFILL
                    && mesh.starts_with("grass:")
                    && layers.iter().any(|layer| {
                        layer
                            .detail
                            .as_ref()
                            .is_some_and(|d| d.spread > 0. && d.grass_scale < 1.)
                    })
                {
                    // A single stone can interrupt several adjacent grass crowns.
                    for salt in [0x3214_f912, 0xd237_5eca, 0x6123_bb2f] {
                        if let Some(d) = self.nearby_detail(id, point, hash ^ salt) {
                            scale *= d.grass_scale;
                            break;
                        }
                    }
                }
                Some((Some(mesh), scale * length, form))
            }
            None => Some((None, length, form)),
        }
    }

    fn max_grass_height(&self) -> f32 {
        self.strokes
            .iter()
            .enumerate()
            .filter(|(id, s)| s.density > 0 && !self.is_plant_layer(*id))
            .map(|(id, s)| {
                let scale = self.mixes.get(&id).map_or(1., |mix| {
                    mix.entries()
                        .filter(|(mesh, _, _)| !shrubs::woody(mesh))
                        .map(|(_, _, scale)| scale[1])
                        .fold(0., f32::max)
                });
                s.length[1] * scale
            })
            .fold(0., f32::max)
    }

    fn grass_tile(
        &self,
        tier: u8,
        origin: [f32; 2],
        [lo, hi]: [[f32; 2]; 2],
        ground: &impl Fn(f32, f32) -> Option<f32>,
    ) -> Vec<Clump> {
        let (size, _, cap) = LEVELS[usize::from(tier)];
        let mut ids: Vec<_> = self
            .paint
            .candidates(lo, hi)
            .filter(|&id| intersects(self.strokes[id], lo, hi))
            .filter_map(|id| {
                let mask = super::zone::TileMask::new(self.area(id, self.strokes[id]), lo, hi)?;
                Some((id, mask))
            })
            .collect();
        ids.sort_unstable_by_key(|entry| entry.0);
        let mut tile = Vec::new();
        for (slot, (id, mask)) in ids.iter().enumerate().rev() {
            let id = *id;
            let mut stroke = self.ground_cover(id);
            let layers = self.terrain_layers(id);
            let count = if tier == DETAIL {
                if !layers.iter().any(|l| l.detail.is_some()) {
                    continue;
                }
                stroke.seed ^= 0x6c91_2a45;
                cap
            } else {
                if stroke.density == 0 {
                    continue;
                }
                if tier == INFILL
                    && stroke.length[1] >= MOWN
                    && !layers.iter().any(|layer| layer.has_short_grass(&stroke))
                    && !(layers.is_empty() && self.mixes.get(&id).is_some_and(|mix| {
                        mix.meshes().any(dense_bundle)
                    }))
                {
                    continue;
                }
                candidate_count(stroke, cap)
            };
            for source in stroke.candidates(origin, size, count) {
                let root = source.position;
                if !mask.contains(root.x, root.z)
                    || ids[slot + 1..]
                        .iter()
                        .any(|(_, later)| later.contains(root.x, root.z))
                {
                    continue;
                }
                let hash = mix(root.x.to_bits() ^ mix(root.z.to_bits()) ^ stroke.seed);
                let Some((mesh, height, form)) = self.ground_mesh(
                    id,
                    tier,
                    Stream::Ground,
                    [root.x, root.z],
                    hash,
                    source.length,
                ) else {
                    continue;
                };
                let mut clump = Clump::seeded(root, mesh, height, form, hash);
                if tier != DETAIL {
                    let Some(mut radius) = clump.grass_radius() else {
                        continue;
                    };
                    let rounding = root.x.abs().max(root.z.abs()) * f32::EPSILON;
                    let clearance = mask.clearance(root.x, root.z) - rounding;
                    // Try the shortest authored length at a verge before leaving
                    // a gap. Preserve the chosen mesh and its palette scale.
                    if radius > clearance && source.length > stroke.length[0] {
                        let ratio = stroke.length[0] / source.length;
                        clump.height *= ratio;
                        radius *= ratio;
                    }
                    if radius > clearance
                        || ids[slot + 1..]
                            .iter()
                            .any(|(_, later)| later.clearance(root.x, root.z) < radius + rounding)
                    {
                        continue;
                    }
                }
                if self.exclusions.as_ref().is_some_and(|e| {
                    e.blocks(
                        [root.x, root.z],
                        clump.grass_radius().unwrap_or(clump.height),
                        false,
                    )
                }) {
                    continue;
                }
                let Some(y) = ground(root.x, root.z).filter(|y| y.is_finite()) else {
                    continue;
                };
                clump.root.y = y;
                tile.push(clump);
                if tile.len() == usize::try_from(cap).unwrap_or(usize::MAX) {
                    break;
                }
            }
            if tile.len() == usize::try_from(cap).unwrap_or(usize::MAX) {
                break;
            }
        }
        // A disc smaller than the wind radius can reject every sampled root
        // even when the centre still holds a shortest-length tuft. Rescue each
        // such disc on its own: another stroke in the same tile must not hide it.
        if tier != DETAIL {
            let (size, _, cap) = LEVELS[usize::from(tier)];
            let cap = usize::try_from(cap).unwrap_or(usize::MAX);
            for (slot, (id, mask)) in ids.iter().enumerate().rev() {
                if tile.len() == cap {
                    break;
                }
                let id = *id;
                let stroke = self.ground_cover(id);
                if stroke.density == 0 {
                    continue;
                }
                let Some([x, z]) = mask.disc_center() else {
                    continue;
                };
                if tile.iter().any(|c| mask.contains(c.root.x, c.root.z)) {
                    continue;
                }
                if x < origin[0] || x >= origin[0] + size || z < origin[1] || z >= origin[1] + size {
                    continue;
                }
                if ids[slot + 1..]
                    .iter()
                    .any(|(_, later)| later.contains(x, z))
                {
                    continue;
                }
                let hash = mix(x.to_bits() ^ mix(z.to_bits()) ^ stroke.seed);
                let Some((mesh, mut height, form)) = self.ground_mesh(
                    id,
                    tier,
                    Stream::Ground,
                    [x, z],
                    hash,
                    stroke.length[1],
                ) else {
                    continue;
                };
                let mut clump = Clump::seeded(Vec3::new(x, 0., z), mesh, height, form, hash);
                let Some(mut radius) = clump.grass_radius() else {
                    continue;
                };
                let rounding = x.abs().max(z.abs()) * f32::EPSILON;
                let clearance = mask.clearance(x, z) - rounding;
                if radius > clearance && stroke.length[1] > stroke.length[0] {
                    let ratio = stroke.length[0] / stroke.length[1];
                    height *= ratio;
                    clump.height = height;
                    radius *= ratio;
                }
                if radius > clearance
                    || ids[slot + 1..]
                        .iter()
                        .any(|(_, later)| later.clearance(x, z) < radius + rounding)
                {
                    continue;
                }
                if self.exclusions.as_ref().is_some_and(|e| {
                    e.blocks([x, z], clump.grass_radius().unwrap_or(clump.height), false)
                }) {
                    continue;
                }
                let Some(y) = ground(x, z).filter(|y| y.is_finite()) else {
                    continue;
                };
                clump.root.y = y;
                tile.push(clump);
            }
        }

        tile
    }

    fn build_tiles(&self, pending: &mut [PendingTile], ground: &SharedGround<'_>) {
        let generate = |tiles: &mut [PendingTile]| {
            for entry in tiles {
                entry.tile = self
                    .grass_tile(entry.key.0, entry.origin, entry.bounds, &ground)
                    .into();
            }
        };
        if pending.len() < 16 {
            return generate(pending);
        }
        std::thread::scope(|scope| {
            let mut chunks = pending.chunks_mut(pending.len().div_ceil(4));
            let first = chunks.next();
            for chunk in chunks {
                scope.spawn(move || generate(chunk));
            }
            if let Some(chunk) = first {
                generate(chunk);
            }
        });
    }

    pub(super) fn refresh_clumps(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
        parallel: Option<&SharedGround<'_>>,
    ) -> bool {
        let close = focus_cell(eye);
        if self.tiles.close == Some(close) && edit.is_none() && dirty.is_none() {
            return false;
        }
        let mut changed = self.project_shrubs(ground, edit.is_some(), dirty);
        let mut next = BTreeMap::new();
        let mut pending = Vec::new();
        let height = self.max_grass_height();
        for (tier, (size, radius, _)) in (0_u8..).zip(LEVELS) {
            if tier == DETAIL
                && !self
                    .stamps
                    .values()
                    .flat_map(|s| &s.layers)
                    .any(|l| l.detail.is_some())
            {
                continue;
            }
            // Short grass in the near tier also uses the infill mesh.
            let margin = height
                * match tier {
                    0 => RADII[0].max(RADII[usize::from(INFILL)]),
                    DETAIL => 0.,
                    _ => RADII[usize::from(tier)],
                };
            let center = [eye.x, eye.z].map(|v| floor_i32(f64::from(v / size)));
            for i in -radius..=radius {
                for j in -radius..=radius {
                    let key = [
                        center[0].saturating_add(i32::from(i)),
                        center[1].saturating_add(i32::from(j)),
                    ];
                    let origin =
                        key.map(|v| genos_math::f32_from_f64(f64::from(v) * f64::from(size)));
                    let key = (tier, key);
                    let upper = origin.map(|x| x + size);
                    // An edge or eraser in the next tile can touch this tile's blades.
                    let lo = origin.map(|p| (p - margin).next_down());
                    let hi = upper.map(|p| (p + margin).next_up());
                    let old = self.tiles.entries.remove(&key);
                    if let Some(ref tile) = old {
                        if !dirty.is_some_and(|touches| touches(origin, upper))
                            && !edit.is_some_and(|stroke| intersects(stroke, lo, hi))
                        {
                            next.insert(key, tile.clone());
                            continue;
                        }
                    }
                    if parallel.is_some() && old.is_none() {
                        pending.push(PendingTile {
                            key,
                            origin,
                            bounds: [lo, hi],
                            tile: Arc::default(),
                        });
                        continue;
                    }
                    let tile = self.grass_tile(tier, origin, [lo, hi], ground);
                    changed |= old.as_deref().unwrap_or_default() != tile;
                    next.insert(key, Arc::from(tile));
                }
            }
        }
        if let Some(sample) = parallel {
            self.build_tiles(&mut pending, sample);
            for entry in pending {
                changed |= !entry.tile.is_empty();
                next.insert(entry.key, entry.tile);
            }
        }
        changed |= self.tiles.close != Some(close) && next.values().any(|tile| !tile.is_empty());
        changed |= self.tiles.entries.values().any(|old| !old.is_empty());
        let rebuild = self.tiles.close.is_none() || edit.is_some();
        self.tiles.entries = next;
        changed |= self.tiles.close != Some(close) && self.tiles.scatter.has_pieces();
        changed |= self.refresh_scatter(eye, ground, rebuild, dirty);
        if changed {
            self.tiles.advance_revision();
        }
        self.tiles.close = Some(close);
        changed
    }
}

fn intersects(stroke: Stroke, lo: [f32; 2], hi: [f32; 2]) -> bool {
    let [x, z] = stroke.center;
    stroke.contains(x.clamp(lo[0], hi[0]), z.clamp(lo[1], hi[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_travel_preserves_clump_order_across_tile_boundaries() -> Result<(), String> {
        let mut field = Grass::terrain(Vec3::ZERO);
        let ground = |x: f32, z: f32| (z >= -8.).then_some(x / 20.);
        field.apply(Stroke {
            center: [165., 0.],
            radius: 55.,
            density: 90,
            length: [0.25, 0.45],
            width: 0.02,
            seed: 1,
        }, ground)?;
        let mut serial = field.clone();
        for x in [16., 128., 160., 184., 0.] {
            let eye = Vec3::new(x, 1., 0.);
            assert_eq!(field.follow_parallel(eye, ground)?, serial.follow(eye, ground)?);
            assert!(field.clumps().eq(serial.clumps()));
            assert!(field.batches().map(crate::strand::Batch::roots)
                .eq(serial.batches().map(crate::strand::Batch::roots)));
            if eye.x.to_bits() == 160_f32.to_bits() {
                assert!(field.root_count() > 0);
                assert!(!field.reproject_changed(ground, |_, _| true)?);
            }
        }
        Ok(())
    }
}
