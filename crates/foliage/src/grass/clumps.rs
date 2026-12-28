//! Stable clump placements for immutable, wind-driven plant meshes.
use super::{mix, Grass, Stroke};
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
const FOCUS_STEP: f32 = 2.;
const LEVELS: [(f32, i16, u32); 4] = [
    (TILE, 9, 512),
    (64., 10, 384),
    (256., 16, 128),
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
        INFILL => (0., 10. + 10. * t),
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

type Key = [i32; 2];

#[derive(Clone, Debug, Default)]
pub(super) struct Tiles {
    close: Option<[i32; 3]>,
    revision: u64,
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
        let [x, y, z] = self
            .tiles
            .close
            .unwrap_or_default()
            .map(|v| genos_math::f32_from_f64((f64::from(v) + 0.5) * f64::from(FOCUS_STEP)));
        let eye = Vec3::new(x, y, z);
        self.tiles
            .entries
            .iter()
            .flat_map(|(&(tier, _), tile)| tile.iter().map(move |tuft| (tier, tuft)))
            .filter(move |(tier, c)| visible(eye, *tier, c, focal_px))
            .map(|(_, c)| c.clone())
    }

    fn ground_mesh(
        &self,
        palette: Option<&super::palette::Palette>,
        hash: u32,
    ) -> Option<(Option<Arc<str>>, f32)> {
        match palette.and_then(|p| p.pick(mix(hash))) {
            Some((mesh, _)) if self.is_tree_mesh(&mesh) => None,
            Some((mesh, scale)) => Some((Some(mesh), scale)),
            None => Some((None, 1.)),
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
        for (tier, (size, radius, cap)) in (0_u8..).zip(LEVELS) {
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
                        let stroke = self.ground_cover(id);
                        if stroke.density == 0 {
                            continue;
                        }
                        if tier == INFILL && stroke.length[1] >= MOWN {
                            continue;
                        }
                        let palette = self.mixes.get(&id);
                        let layers = self.terrain_layers(id);
                        // Scale a stable candidate prefix. Changing a mesh list
                        // cannot change how much ground the stroke occupies.
                        let full = if stroke.length[1] < MOWN { 110 } else { 225 };
                        let count = (stroke.density.min(full) * cap).div_ceil(full);
                        for source in stroke.candidates(origin, size, count) {
                            let mut root = source.position;
                            if !mask.contains(root.x, root.z)
                                || ids[slot + 1..]
                                    .iter()
                                    .any(|(_, later)| later.contains(root.x, root.z))
                            {
                                continue;
                            }
                            let Some(y) = ground(root.x, root.z).filter(|y| y.is_finite()) else {
                                continue;
                            };
                            root.y = y;
                            let hash = mix(root.x.to_bits() ^ mix(root.z.to_bits()) ^ stroke.seed);
                            let palette = if layers.is_empty() {
                                palette
                            } else {
                                let Some(local) =
                                    super::terrain::planted(layers, [root.x, root.z], hash)
                                else {
                                    continue;
                                };
                                Some(local)
                            };
                            let Some((mesh, scale)) = self.ground_mesh(palette, hash) else {
                                continue;
                            };
                            tile.push(Clump {
                                root,
                                mesh,
                                height: source.length * scale,
                                yaw: f32::from(u16::try_from(hash >> 16).unwrap_or_default())
                                    * std::f32::consts::TAU
                                    / 65536.,
                                variant: (if tier == 0 && stroke.length[1] < MOWN {
                                    3
                                } else {
                                    tier
                                }) * 8
                                    + hash.to_le_bytes()[0] % 8,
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
