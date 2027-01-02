use super::{fully_outside, relief, Bounds, FixedTerrainInstance, Index, PixelExtent, World};
use crate::DrawKind;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Debug, Default)]
pub(super) struct Hierarchy {
    cells: Vec<(Bounds, Vec<Branch>)>,
    pub first_proxy: usize,
}

type Cuts = Arc<[(f32, Vec<usize>)]>;

#[derive(Debug)]
struct Branch {
    bounds: Bounds,
    lod_scale: f32,
    cuts: Cuts,
    placement: usize,
    children: Vec<Branch>,
    originals: Vec<(usize, usize)>,
}

pub(super) fn enclosing(boxes: impl Iterator<Item = Bounds>) -> Bounds {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for b in boxes {
        for i in 0..3 {
            lo[i] = lo[i].min(b.center[i] - b.half[i]);
            hi[i] = hi[i].max(b.center[i] + b.half[i]);
        }
    }
    let center = std::array::from_fn(|i| lo[i].midpoint(hi[i]));
    Bounds {
        center,
        half: std::array::from_fn(|i| {
            (hi[i].next_up() - center[i])
                .max(center[i] - lo[i].next_down())
                .next_up()
        }),
    }
}

impl Index {
    pub(super) fn build_levels(
        &mut self,
        world: &World,
        slots: &mut HashMap<usize, usize>,
    ) -> Vec<bool> {
        self.levels.first_proxy = self.prototypes.len();
        if world.object_levels.is_empty() {
            return Vec::new();
        }
        let mut grouped = vec![false; world.fixed_scenery.len()];
        let mut cells = BTreeMap::<_, Vec<Branch>>::new();
        let mut cuts = HashMap::new();
        for layout in &world.object_levels {
            let base = layout.base;
            let mut bind = |levels: &Cuts, anchor: usize, bounds: Bounds, lod_scale: f32| {
                let key = (base, levels.as_ptr());
                let choices = cuts.entry(key).or_insert_with(|| -> Cuts {
                    levels
                        .iter()
                        .map(|(pixels, draws)| {
                            let ids = draws
                                .iter()
                                .map(|&id| {
                                    *slots.entry(base + id).or_insert_with(|| {
                                        self.prototypes.push(base + id);
                                        self.prototypes.len() - 1
                                    })
                                })
                                .collect();
                            (*pixels, ids)
                        })
                        .collect()
                });
                let placement = self.instances.len();
                if let DrawKind::Mesh { pose, .. } = &world.objects[anchor].kind {
                    self.instances
                        .push(FixedTerrainInstance::placement(*pose, bounds, lod_scale));
                }
                Branch {
                    bounds,
                    lod_scale,
                    cuts: choices.clone(),
                    placement,
                    children: vec![],
                    originals: vec![],
                }
            };
            for group in &*layout.groups {
                let active = group.parts.iter().flat_map(|p| &p.draws).all(|&id| {
                    world
                        .fixed_scenery
                        .get(base + id)
                        .is_some_and(Option::is_some)
                });
                if !active {
                    continue;
                }
                let mut children = Vec::with_capacity(group.parts.len());
                for part in &group.parts {
                    let bounds = enclosing(
                        part.draws
                            .iter()
                            .filter_map(|&id| world.fixed_scenery[base + id]),
                    );
                    let scale = part.draws.iter().map(|&i| world.lod_scale(base + i)).fold(0., f32::max);
                    let mut child = bind(&part.levels, base + part.draws[0], bounds, scale);
                    for &id in &part.draws {
                        let index = base + id;
                        grouped[index] = true;
                        child
                            .originals
                            .push((world.terrain_prototypes[index], index));
                    }
                    children.push(child);
                }
                let root = if children.len() == 1 {
                    children.swap_remove(0)
                } else {
                    let bounds = enclosing(children.iter().map(|b| b.bounds));
                    let scale = children.iter().map(|b| b.lod_scale).fold(0., f32::max);
                    let mut root = bind(&group.levels, base + group.parts[0].draws[0], bounds, scale);
                    root.children = children;
                    root
                };
                let key = root.bounds.center.map(|x| (x / 64.).floor().to_bits());
                cells.entry(key).or_default().push(root);
            }
        }
        for mut cell in cells.into_values() {
            for group in &mut cell {
                for (id, _) in group
                    .originals
                    .iter_mut()
                    .chain(group.children.iter_mut().flat_map(|b| &mut b.originals))
                {
                    *id = slots[id];
                }
            }
            let bounds = enclosing(cell.iter().map(|b| b.bounds));
            self.levels.cells.push((bounds, cell));
        }
        grouped
    }
}

impl Hierarchy {
    pub(super) fn select(
        &self,
        world: &World,
        planes: &[[f32; 4]; 6],
        pixels: Option<&PixelExtent>,
        eye: [f32; 3],
        selected: &mut [Vec<usize>],
        visible: &mut Vec<usize>,
    ) -> Vec<super::LevelView> {
        let mut views = vec![super::LevelView::default(); selected.len() - self.first_proxy];
        let project = |bounds| {
            let b = world.projected_bounds(bounds, eye);
            (!planes.iter().any(|p| fully_outside(*p, b))).then_some(b)
        };
        let mut emit = |branch: &Branch, selected: &mut [Vec<usize>]| {
            let Some(b) = project(branch.bounds) else {
                return true;
            };
            let Some(p) = pixels else { return false };
            if p.subpixel(b) {
                return true;
            }
            let [a, b_y, c, d] = p.depth;
            let [x, y, z] = b.center;
            let [hx, hy, hz] = b.half;
            let nearest =
                a * x + b_y * y + c * z + d - (a.abs() * hx + b_y.abs() * hy + c.abs() * hz);
            let diameter = 2. * hx.max(hy).max(hz);
            if nearest <= 0. || !relief::outside_refinement(branch.bounds, eye) {
                return false;
            }
            if let Some((_, ids)) = branch
                .cuts
                .iter()
                .find(|(pixels, _)| diameter * p.focal * branch.lod_scale <= *pixels * nearest)
            {
                let span = diameter * p.focal / nearest;
                for &id in ids {
                    let view = &mut views[id - self.first_proxy];
                    if view.pixels == 0. || nearest < view.depth {
                        view.depth = nearest;
                    }
                    view.pixels = view.pixels.max(span);
                    selected[id].push(branch.placement);
                }
                return true;
            }
            false
        };
        for (bounds, groups) in &self.cells {
            if project(*bounds).is_none() {
                continue;
            }
            for root in groups {
                if !root.children.is_empty() && emit(root, selected) {
                    continue;
                }
                let parts = if root.children.is_empty() {
                    std::slice::from_ref(root)
                } else {
                    &root.children
                };
                for part in parts {
                    if emit(part, selected) {
                        continue;
                    }
                    for &(slot, id) in &part.originals {
                        if relief::outside_refinement(part.bounds, eye) {
                            selected[slot].push(id);
                        } else {
                            visible.push(id);
                        }
                    }
                }
            }
        }
        views
    }
}

#[cfg(test)]
mod tests;
