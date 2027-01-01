//! Shrubs use the original near-field candidate grids, including the
//! additional short-lawn rolls. Grass rings must never replace these roots.
use super::{mix, Clump, Grass, Stream, INFILL, LEVELS, MOWN};
use genos_math::{f32_from_f64, floor_i32};
use std::sync::Arc;

pub(super) fn woody(id: &str) -> bool {
    id != "grass" && !id.starts_with("grass:")
}

impl Grass {
    // Plant once per edit. A changed ground tile only updates elevations.
    pub(super) fn project_shrubs(
        &mut self,
        ground: &impl Fn(f32, f32) -> Option<f32>,
        repaint: bool,
        dirty: Option<&dyn Fn([f32; 2], [f32; 2]) -> bool>,
    ) -> bool {
        let rebuild = self.tiles.close.is_none();
        let mut start = 0;
        if rebuild {
            self.tiles.shrubs = Arc::new(self.plant_shrubs(0));
        } else if repaint {
            // Paint masks older roots even when the new brush is all grass.
            let id = self.strokes.len() - 1;
            let added = self.plant_shrubs(id);
            let mut plants = std::mem::take(&mut self.tiles.shrubs);
            let roots = Arc::make_mut(&mut plants);
            roots.retain(|c| !self.contains_point(id, [c.root.x, c.root.z]));
            start = roots.len();
            roots.extend(added);
            self.tiles.shrubs = plants;
        } else if dirty.is_none() {
            return false;
        }
        let mut changed = rebuild || repaint;
        for plant in &mut Arc::make_mut(&mut self.tiles.shrubs)[start..] {
            let p = [plant.root.x, plant.root.z];
            if rebuild || repaint || dirty.is_some_and(|overlaps| overlaps(p, p)) {
                let y = ground(p[0], p[1]).unwrap_or(f32::NAN);
                changed |= y.to_bits() != plant.root.y.to_bits();
                plant.root.y = y;
            }
        }
        changed
    }

    fn plant_shrubs(&self, first: usize) -> Vec<Clump> {
        let mut out = Vec::new();
        let shrub = |id: &str| woody(id) && !self.is_tree_mesh(id);
        for (&id, palette) in self.mixes.range(first..) {
            let stroke = self.strokes[id];
            if self.is_plant_layer(id) || stroke.density == 0 || !palette.meshes().any(shrub) {
                continue;
            }
            let layers = self.terrain_layers(id);
            for stream in [Stream::Ground, Stream::Shrubs] {
                let mut ranges = Vec::new();
                if layers.is_empty() && stream == Stream::Ground {
                    ranges.extend(palette.ranges(shrub));
                }
                for layer in layers {
                    let (palette, density) = layer.planting(stream);
                    if density > 0. {
                        ranges.extend(palette.ranges(shrub));
                    }
                }
                if ranges.is_empty() {
                    continue;
                }
                let mut stroke = stroke;
                if stream == Stream::Shrubs {
                    stroke.seed ^= 0x3c71_90b5;
                }
                let short = stroke.length[1] < MOWN;
                for tier in [0, INFILL] {
                    if tier == INFILL && !short {
                        continue;
                    }
                    let (size, _, cap) = LEVELS[usize::from(tier)];
                    let count = super::candidate_count(stroke, cap);
                    let [lo, hi] = [-stroke.radius, stroke.radius]
                        .map(|r| stroke.center.map(|p| floor_i32(f64::from((p + r) / size))));
                    for x in lo[0]..=hi[0] {
                        for z in lo[1]..=hi[1] {
                            let origin =
                                [x, z].map(|i| f32_from_f64(f64::from(i) * f64::from(size)));
                            let upper = origin.map(|p| p + size);
                            if !super::intersects(stroke, origin, upper) {
                                continue;
                            }
                            let hash =
                                |x: f32, z: f32| mix(x.to_bits() ^ mix(z.to_bits()) ^ stroke.seed);
                            let possible = |x, z| {
                                let roll = u64::from(mix(hash(x, z)));
                                ranges.iter().any(|range| range.contains(&roll))
                            };
                            for source in stroke.selected_candidates(origin, size, count, possible)
                            {
                                let root = source.position;
                                let point = [root.x, root.z];
                                if !self.contains_point(id, point)
                                    || self.paint.candidates(point, point).any(|other| {
                                        other > id && self.contains_point(other, point)
                                    })
                                {
                                    continue;
                                }
                                let hash = hash(root.x, root.z);
                                let Some((Some(mesh), height, form)) =
                                    self.ground_mesh(id, tier, stream, point, hash, source.length)
                                else {
                                    continue;
                                };
                                if woody(&mesh)
                                    && !self
                                        .exclusions
                                        .as_ref()
                                        .is_some_and(|e| e.blocks(point, height, true))
                                {
                                    out.push(Clump::seeded(root, Some(mesh), height, form, hash));
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }
}
