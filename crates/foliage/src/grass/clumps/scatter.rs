use super::{mix, visible, Clump, Grass, Key, Tiles, DETAIL, FOCUS_STEP, TILE};
use crate::grass::meadow::random;
use genos_math::{f32_from_f64, floor_i32, Vec3};
use std::{collections::BTreeMap, sync::Arc};

// Cache by source tile. A root can contribute up to 8 m beyond its edge,
// while the last rigid detail retires at 20 m from the quantized eye.
const RING: i32 = 2;
const MAX_PIECES: usize = 4096;
const MAX_SOURCES: usize = 8192;

#[derive(Clone, Copy, Debug)]
struct Source {
    point: [f32; 2],
    layer: usize,
    kind: &'static str,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Scatter {
    sources: Arc<BTreeMap<Key, Vec<Source>>>,
    tiles: BTreeMap<Key, Arc<[Clump]>>,
}

fn tile(point: [f32; 2]) -> Key {
    point.map(|v| floor_i32(f64::from(v / TILE)))
}

impl Scatter {
    pub(super) fn has_pieces(&self) -> bool {
        self.tiles.values().any(|v| !v.is_empty())
    }
}

impl Tiles {
    pub(in crate::grass) fn advance_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

impl Grass {
    pub(super) fn scattered_details(&self) -> impl Iterator<Item = Clump> + '_ {
        let [x, y, z] = self
            .tiles
            .close
            .unwrap_or_default()
            .map(|v| f32_from_f64((f64::from(v) + 0.5) * f64::from(FOCUS_STEP)));
        let eye = Vec3::new(x, y, z);
        self.tiles
            .scatter
            .tiles
            .values()
            .flat_map(|items| items.iter())
            .filter(move |c| visible(eye, DETAIL, c, 0.))
            .cloned()
    }

    fn paint_at(&self, point: [f32; 2]) -> Option<usize> {
        self.paint
            .candidates(point, point)
            .filter(|&id| self.contains_point(id, point))
            .max()
    }

    fn source(&self, c: &Clump, layer: Option<usize>) -> Option<Source> {
        let kind = self.litter_kind(c);
        if self.library.litter.get(kind)?.ratio == 0. {
            return None;
        }
        let point = [c.root.x, c.root.z];
        Some(Source {
            point,
            layer: layer.or_else(|| self.paint_at(point))?,
            kind,
        })
    }

    fn scatter_index(&self) -> BTreeMap<Key, Vec<Source>> {
        let mut index = BTreeMap::new();
        let mut add = |source: Source| {
            let list: &mut Vec<Source> = index.entry(tile(source.point)).or_default();
            if list.len() < MAX_SOURCES {
                list.push(source);
            }
        };
        let mut roots = Vec::new();
        for (&id, sites) in &self.plants {
            roots.clear();
            self.resolve_layer(id, sites, &mut roots);
            roots
                .iter()
                .filter_map(|c| self.source(c, Some(id)))
                .for_each(&mut add);
        }
        self.tiles
            .shrubs
            .iter()
            .filter_map(|c| self.source(c, None))
            .for_each(add);
        index
    }

    pub(in crate::grass) fn refresh_scatter(
        &mut self,
        eye: Vec3,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        rebuild: bool,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
    ) -> bool {
        if self.library.litter.is_empty() {
            return false;
        }
        if rebuild {
            self.tiles.scatter.sources = Arc::new(self.scatter_index());
        }
        let mut next = BTreeMap::new();
        let mut changed = false;
        let [x, z] = tile([eye.x, eye.z]);
        for i in -RING..=RING {
            for j in -RING..=RING {
                let key = [x.saturating_add(i), z.saturating_add(j)];
                let center = key.map(|v| f32_from_f64(f64::from(v) + 0.5) * TILE);
                let old = self.tiles.scatter.tiles.remove(&key);
                if !rebuild
                    && !dirty.is_some_and(|test| {
                        test(center.map(|v| v - TILE), center.map(|v| v + TILE))
                    })
                {
                    if let Some(items) = old {
                        next.insert(key, items);
                        continue;
                    }
                }
                let items = self.scatter_tile(key, center, ground);
                changed |= old.as_deref().unwrap_or_default() != items;
                next.insert(key, Arc::from(items));
            }
        }
        changed |= self.tiles.scatter.tiles.values().any(|v| !v.is_empty());
        self.tiles.scatter.tiles = next;
        changed
    }

    fn scatter_tile(
        &self,
        key: Key,
        center: [f32; 2],
        ground: &impl Fn(f32, f32) -> Option<f32>,
    ) -> Vec<Clump> {
        let trees = self.painted_trees(center, TILE * std::f32::consts::FRAC_1_SQRT_2);
        let authored = self
            .tiles
            .scatter
            .sources
            .get(&key)
            .into_iter()
            .flatten()
            .copied();
        let procedural = trees
            .iter()
            .filter(|c| tile([c.root.x, c.root.z]) == key)
            .chain(
                self.tiles
                    .entries
                    .get(&(0, key))
                    .into_iter()
                    .flat_map(|roots| roots.iter()),
            )
            .filter_map(|c| self.source(c, None));
        let mut pieces = Vec::new();
        for source in procedural.chain(authored).take(MAX_SOURCES) {
            let Source {
                point: [x, z],
                layer,
                kind,
            } = source;
            let rule = &self.library.litter[kind];
            let seed = mix(x.to_bits() ^ mix(z.to_bits()) ^ self.strokes[layer].seed ^ 0x34be_2315);
            if random(seed) >= rule.ratio || !ground(x, z).is_some_and(f32::is_finite) {
                continue;
            }
            let [min, max] = rule.count;
            let count = min + mix(seed ^ 0xb9ab_0edc) % (1 + max - min);
            let [near, far] = rule.radius;
            for index in 0..count {
                let hash = mix(seed ^ index.wrapping_mul(0x9e37_79b9));
                let Some((mesh, height)) = rule.palette.pick(mix(hash ^ 0x177d_a891)) else {
                    continue;
                };
                let radius = near + (far - near) * random(hash ^ 0xe17d_6823);
                let (dx, dz) = (random(hash ^ 0x1dab_83e1) * std::f32::consts::TAU).sin_cos();
                let point = [x + radius * dx, z + radius * dz];
                if !self.permits_litter(layer, point, height) {
                    continue;
                }
                let Some(y) = ground(point[0], point[1]).filter(|v| v.is_finite()) else {
                    continue;
                };
                pieces.push(Clump::seeded(
                    Vec3::new(point[0], y, point[1]),
                    Some(mesh),
                    height,
                    DETAIL,
                    hash,
                ));
                if pieces.len() == MAX_PIECES {
                    return pieces;
                }
            }
        }
        pieces
    }

    fn permits_litter(&self, source: usize, point: [f32; 2], radius: f32) -> bool {
        let [x, z] = point;
        let area = self.area(source, self.strokes[source]);
        if !area.contains(x, z)
            || area.edge_distance(x, z, radius) < radius
            || self
                .exclusions
                .as_ref()
                .is_some_and(|e| e.blocks(point, radius, false))
        {
            return false;
        }
        let lo = point.map(|v| v - radius);
        let hi = point.map(|v| v + radius);
        !self.paint.candidates(lo, hi).any(|id| {
            let stroke = self.strokes[id];
            if id <= source && stroke.density > 0 {
                return false;
            }
            let mask = self.area(id, stroke);
            mask.contains(x, z) || mask.edge_distance(x, z, radius) <= radius
        })
    }
}
