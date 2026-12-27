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
// Tile size, radius in tiles, instance budget and minimum brush length.
// Short mown grass blends into the terrain texture beyond the near tier.
const MOWN: f32 = 0.35;
const INFILL: u8 = 3;
const FOCUS_STEP: f32 = 2.;
const LEVELS: [(f32, i16, u32, f32); 4] = [
    (TILE, 5, 512, 0.),
    (64., 6, 384, 0.35),
    (512., 5, 512, 0.7),
    (4., 5, 256, 0.),
];
type Key = [i32; 2];

#[derive(Clone, Debug, Default)]
pub(super) struct Tiles {
    center: Option<Key>,
    close: Option<Key>,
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
        let [x, z] = self
            .tiles
            .center
            .unwrap_or_default()
            .map(|v| genos_math::f32_from_f64(f64::from(v) * f64::from(TILE)) + TILE * 0.5);
        let [cx, cz] = self
            .tiles
            .close
            .unwrap_or_default()
            .map(|v| genos_math::f32_from_f64((f64::from(v) + 0.5) * f64::from(FOCUS_STEP)));
        self.tiles
            .entries
            .iter()
            .flat_map(|(&(tier, _), tile)| tile.iter().map(move |tuft| (tier, tuft)))
            .filter(move |(tier, c)| {
                let d = (x - c.root.x).abs().max((z - c.root.z).abs());
                // Retreat to scattered small stands on the way to the horizon.
                // A world-space rank keeps clumps stable when the view turns.
                let rank = || {
                    let key = mix(c.root.x.to_bits() ^ mix(c.root.z.to_bits()));
                    f32::from(key.to_le_bytes()[0]) / 256.
                };
                if *tier == INFILL {
                    // Retain dense turf at the feet. Each bundle has its own
                    // stable removal distance, feathering the outer ten metres.
                    let radius = 10. + 10. * rank();
                    return (cx - c.root.x).powi(2) + (cz - c.root.z).powi(2) < radius * radius;
                }
                match c.variant / 8 {
                    0 | 3 => d < 80.,
                    1 => {
                        let cell = |v: f32| floor_i32(f64::from(v / 32.)).cast_unsigned();
                        let patch = mix(cell(c.root.x) ^ mix(cell(c.root.z)));
                        (80. ..352.).contains(&d) && (d < 160. || patch % 5 >= 2 || rank() < 0.22)
                    }
                    _ => (352. ..2560.).contains(&d) && rank() < (900. / d).powi(2).max(0.19),
                }
            })
            .map(|(_, c)| c.clone())
    }

    pub(super) fn refresh_clumps(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        edit: Option<Stroke>,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
    ) -> bool {
        let center = [eye.x, eye.z].map(|v| floor_i32(f64::from(v / TILE)));
        let close = [eye.x, eye.z].map(|v| floor_i32(f64::from(v / FOCUS_STEP)));
        if self.tiles.close == Some(close) && edit.is_none() && dirty.is_none() {
            return false;
        }
        let mut changed = false;
        let mut next = BTreeMap::new();
        for (tier, (size, radius, cap, min_length)) in (0_u8..).zip(LEVELS) {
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
                        .collect();
                    ids.sort_unstable();
                    let mut tile = Vec::new();
                    for (slot, &id) in ids.iter().enumerate().rev() {
                        let stroke = self.strokes[id];
                        if stroke.length[1] < min_length || stroke.density == 0 {
                            continue;
                        }
                        if tier == INFILL && stroke.length[1] >= MOWN {
                            continue;
                        }
                        let palette = self.mixes.get(&id);
                        // Scale a stable candidate prefix. Changing a mesh list
                        // cannot change how much ground the stroke occupies.
                        let full = if stroke.length[1] < MOWN { 110 } else { 225 };
                        let count = (stroke.density.min(full) * cap).div_ceil(full);
                        for source in stroke.candidates(origin, size, count) {
                            let mut root = source.position;
                            if !self.contains_point(id, [root.x, root.z])
                                || ids[slot + 1..]
                                    .iter()
                                    .any(|&later| self.contains_point(later, [root.x, root.z]))
                            {
                                continue;
                            }
                            let Some(y) = ground(root.x, root.z).filter(|y| y.is_finite()) else {
                                continue;
                            };
                            root.y = y;
                            let hash = mix(root.x.to_bits() ^ mix(root.z.to_bits()) ^ stroke.seed);
                            let (mesh, scale) = palette
                                .and_then(|p| p.pick(mix(hash)))
                                .map_or((None, 1.), |(mesh, scale)| (Some(mesh), scale));
                            tile.push(Clump {
                                root,
                                mesh,
                                height: source.length * scale,
                                yaw: f32::from(u16::try_from(hash >> 16).unwrap_or_default())
                                    * std::f32::consts::TAU
                                    / 65536.,
                                variant: (if stroke.length[1] < MOWN { 3 } else { tier }) * 8
                                    + hash.to_le_bytes()[0] % 8,
                            });
                            if tile.len() == cap as usize {
                                break;
                            }
                        }
                        if tile.len() == cap as usize {
                            break;
                        }
                    }
                    changed |= old.as_deref().unwrap_or_default() != tile;
                    next.insert(key, Arc::from(tile));
                }
            }
        }
        changed |= self.tiles.center != Some(center) && next.values().any(|tile| !tile.is_empty());
        changed |= self.tiles.close != Some(close)
            && next
                .iter()
                .any(|(&(tier, _), tile)| tier == INFILL && !tile.is_empty());
        changed |= self.tiles.entries.values().any(|old| !old.is_empty());
        if changed {
            self.tiles.revision = self.tiles.revision.wrapping_add(1);
        }
        self.tiles.center = Some(center);
        self.tiles.close = Some(close);
        self.tiles.entries = next;
        changed
    }
}

fn intersects(stroke: Stroke, lo: [f32; 2], hi: [f32; 2]) -> bool {
    let [x, z] = stroke.center;
    stroke.contains(x.clamp(lo[0], hi[0]), z.clamp(lo[1], hi[1]))
}
