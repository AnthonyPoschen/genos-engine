//! Stable clump placements for immutable, wind-driven plant meshes.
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

const TILE: f32 = 16.;
// Every streamed square encloses its tier's largest visibility sphere.
// Its border must never determine where a visible tuft disappears.
const MOWN: f32 = 0.35;
const INFILL: u8 = 3;
const DETAIL: u8 = 4;
const FOCUS_STEP: f32 = 2.;
const LEVELS: [(f32, i16, u32); 5] = [
    (TILE, 9, 512),
    (64., 10, 384),
    (256., 16, 128),
    (4., 5, 256),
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
        if tuft
            .mesh
            .as_ref()
            .is_some_and(|id| !id.starts_with("grass:"))
        {
            let delta = eye - tuft.root;
            if delta.x * delta.x + delta.z * delta.z >= super::SHRUB_RADIUS_M.powi(2) {
                return false;
            }
        } else {
            // Fade subpixel fans into the continuous terrain layer. Retire
            // different roots at different sizes, independent of tile order.
            let pixels = 0.02 + 0.12 * rank(mix(hash ^ 0xa1da_9c77));
            if (tuft.height * focal_px).powi(2) < d2 * pixels * pixels {
                return false;
            }
        }
    }
    // Keep irregular stands in the middle distance. Interpolate the habitat
    // field across tile seams, and stagger each root's transition into a gap.
    if tier == 1 && d2 > 128. * 128. && tuft.height >= MOWN {
        let habitat = super::meadow::noise(tuft.root.x / 32., tuft.root.z / 32.);
        let removal = 128. + 64. * rank(mix(hash ^ 0xc028_7a21));
        if d2 > removal * removal && habitat < -0.08 && rank(mix(hash ^ 0x6527_8391)) > 0.16 {
            return false;
        }
    }
    let (inner, outer) = match tier {
        INFILL | DETAIL => (0., 10. + 10. * t),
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
    d2 >= inner * inner && d2 < outer * outer
}

fn short_grass(mesh: &str, max_scale: f32, max_length: f32) -> bool {
    mesh.starts_with("grass:") && max_scale * max_length < MOWN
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

#[derive(Clone, Debug, Default)]
pub(super) struct Tiles {
    close: Option<[i32; 3]>,
    revision: u64,
    entries: BTreeMap<(u8, Stream, Key), Arc<[Clump]>>,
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
        self.visible_tiles(focal_px, false)
    }

    pub fn details(&self) -> impl Iterator<Item = Clump> + '_ {
        self.visible_tiles(0., true)
    }

    fn visible_tiles(&self, focal_px: f32, detail: bool) -> impl Iterator<Item = Clump> + '_ {
        let [x, y, z] = self
            .tiles
            .close
            .unwrap_or_default()
            .map(|v| genos_math::f32_from_f64((f64::from(v) + 0.5) * f64::from(FOCUS_STEP)));
        let eye = Vec3::new(x, y, z);
        self.tiles
            .entries
            .iter()
            .filter(move |((tier, _, _), _)| (*tier == DETAIL) == detail)
            .flat_map(|(&(tier, _, _), tile)| tile.iter().map(move |tuft| (tier, tuft)))
            .filter(move |(tier, c)| visible(eye, *tier, c, focal_px))
            .map(|(_, c)| c.clone())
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
            || (!layers.is_empty()
                && choice
                    .as_ref()
                    .is_some_and(|(mesh, _, high)| short_grass(mesh, *high, max_length)));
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

    pub(super) fn refresh_clumps(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
    ) -> bool {
        let close = [eye.x, eye.y, eye.z].map(|v| floor_i32(f64::from(v / FOCUS_STEP)));
        if self.tiles.close == Some(close) && edit.is_none() && dirty.is_none() {
            return false;
        }
        let mut changed = false;
        let mut next = BTreeMap::new();
        let shrubs = |layer: &super::TerrainLayer| {
            let (palette, density) = layer.planting(Stream::Shrubs);
            density > 0. && palette.meshes().any(|id| !self.tree_meshes.contains(id))
        };
        let has_shrubs = self.stamps.values().flat_map(|s| &s.layers).any(shrubs);
        let levels = (0_u8..)
            .zip(LEVELS)
            .map(|(tier, level)| (tier, Stream::Ground, level))
            .chain(
                (0_u8..)
                    .zip(LEVELS)
                    .take(usize::from(INFILL))
                    .filter(|_| has_shrubs)
                    .map(|(tier, level)| (tier, Stream::Shrubs, level)),
            );
        for (tier, stream, (size, radius, cap)) in levels {
            if tier == DETAIL
                && !self
                    .stamps
                    .values()
                    .flat_map(|s| &s.layers)
                    .any(|l| l.detail.is_some())
            {
                continue;
            }
            let center = [eye.x, eye.z].map(|v| floor_i32(f64::from(v / size)));
            for i in -radius..=radius {
                for j in -radius..=radius {
                    let key = [
                        center[0].saturating_add(i32::from(i)),
                        center[1].saturating_add(i32::from(j)),
                    ];
                    let origin =
                        key.map(|v| genos_math::f32_from_f64(f64::from(v) * f64::from(size)));
                    let key = (tier, stream, key);
                    let upper = origin.map(|x| x + size);
                    let old = self.tiles.entries.remove(&key);
                    if let Some(ref tile) = old {
                        if !dirty.is_some_and(|touches| touches(origin, upper))
                            && !edit.is_some_and(|stroke| intersects(stroke, origin, upper))
                        {
                            next.insert(key, tile.clone());
                            continue;
                        }
                    }
                    let mut ids: Vec<_> = self
                        .paint
                        .candidates(origin, upper)
                        .filter(|&id| intersects(self.strokes[id], origin, upper))
                        .filter_map(|id| {
                            let mask = super::zone::TileMask::new(
                                self.area(id, self.strokes[id]),
                                origin,
                                upper,
                            )?;
                            Some((id, mask))
                        })
                        .collect();
                    ids.sort_unstable_by_key(|entry| entry.0);
                    let mut tile = Vec::new();
                    for (slot, (id, mask)) in ids.iter().enumerate().rev() {
                        let id = *id;
                        let mut stroke = self.ground_cover(id);
                        let layers = self.terrain_layers(id);
                        if stream == Stream::Shrubs {
                            if !layers.iter().any(shrubs) {
                                continue;
                            }
                            stroke.seed ^= 0x3c71_90b5;
                        }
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
                            {
                                continue;
                            }
                            let full = if stroke.length[1] < MOWN { 110 } else { 225 };
                            (stroke.density.min(full) * cap).div_ceil(full)
                        };
                        for source in stroke.candidates(origin, size, count) {
                            let mut root = source.position;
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
                                stream,
                                [root.x, root.z],
                                hash,
                                source.length,
                            ) else {
                                continue;
                            };
                            let Some(y) = ground(root.x, root.z).filter(|y| y.is_finite()) else {
                                continue;
                            };
                            root.y = y;
                            tile.push(Clump {
                                root,
                                mesh,
                                height,
                                yaw: f32::from(u16::try_from(hash >> 16).unwrap_or_default())
                                    * std::f32::consts::TAU
                                    / 65536.,
                                variant: form * 8 + hash.to_le_bytes()[0] % 8,
                            });
                            if tile.len() == usize::try_from(cap).unwrap_or(usize::MAX) {
                                break;
                            }
                        }
                        if tile.len() == usize::try_from(cap).unwrap_or(usize::MAX) {
                            break;
                        }
                    }
                    changed |= old.as_deref().unwrap_or_default() != tile;
                    next.insert(key, Arc::from(tile));
                }
            }
        }
        changed |= self.tiles.close != Some(close) && next.values().any(|tile| !tile.is_empty());
        changed |= self.tiles.entries.values().any(|old| !old.is_empty());
        if changed {
            self.tiles.revision = self.tiles.revision.wrapping_add(1);
        }
        self.tiles.close = Some(close);
        self.tiles.entries = next;
        changed
    }
}

fn intersects(stroke: Stroke, lo: [f32; 2], hi: [f32; 2]) -> bool {
    let [x, z] = stroke.center;
    stroke.contains(x.clamp(lo[0], hi[0]), z.clamp(lo[1], hi[1]))
}
