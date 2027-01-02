//! Bind each authored level to the original draw indices. All collision,
//! picking, damage and lighting continue to refer to the source model.
use crate::{DrawKind, World};
use genos_load::{GltfScene, ObjectLevels, ObjectTemplate};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub base: usize,
    pub len: usize,
    pub first_proxy: usize,
    pub groups: Arc<[Group]>,
}

#[derive(Debug)]
pub(crate) struct Group {
    pub levels: Levels,
    pub parts: Vec<Part>,
}

pub(super) type Levels = Arc<[(f32, Vec<usize>)]>;

#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub levels: Levels,
    pub draws: Vec<usize>,
}

fn compose(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    std::array::from_fn(|i| (0..4).map(|k| a[4 * k + i % 4] * b[(i / 4) * 4 + k]).sum())
}

fn location(matrix: &[f32; 16]) -> [u32; 2] {
    [matrix[12], matrix[14]].map(|v| (v * 4.).round().to_bits())
}

fn matches(actual: &[f32; 16], expected: &[f32; 16]) -> bool {
    actual
        .iter()
        .zip(expected)
        .enumerate()
        .all(|(i, (a, b))| (a - b).abs() <= if (12..15).contains(&i) { 0.010 } else { 0.0001 })
}

fn find_groups(
    scene: &GltfScene,
    parts: &mut [Option<Part>],
    template: &ObjectTemplate,
    levels: &Levels,
    groups: &mut Vec<Group>,
) {
    let mut lookup = HashMap::<_, Vec<_>>::new();
    for (i, instance) in scene.instances.iter().enumerate() {
        if parts[i].is_some() {
            lookup
                .entry((instance.node_name.as_deref(), location(&instance.transform)))
                .or_default()
                .push(i);
        }
    }
    let Some((name, _)) = template.members.first() else {
        return;
    };
    let mut found = Vec::with_capacity(template.members.len());
    for (i, node) in scene.instances.iter().enumerate() {
        if parts[i].is_none() || node.node_name.as_ref() != Some(name) {
            continue;
        }
        found.clear();
        found.push(i);
        for (child, local) in &template.members[1..] {
            let expected = compose(&node.transform, local);
            let Some(indices) = lookup.get(&(Some(child.as_str()), location(&expected))) else {
                break;
            };
            let Some(&id) = indices.iter().find(|&&id| {
                parts[id].is_some()
                    && !found.contains(&id)
                    && matches(&scene.instances[id].transform, &expected)
            }) else {
                break;
            };
            found.push(id);
        }
        if found.len() == template.members.len() {
            groups.push(Group {
                levels: levels.clone(),
                parts: found.iter().filter_map(|&id| parts[id].take()).collect(),
            });
        }
    }
}

impl World {
    fn can_use_levels(&self, id: usize) -> bool {
        let Some(object) = self.objects.get(id) else {
            return false;
        };
        let DrawKind::Mesh {
            surface, emission, ..
        } = &object.kind
        else {
            return false;
        };
        !object.hidden
            && !object.affects_light
            && emission.iter().all(|&value| value == 0.)
            && crate::nanite_world::object_is_nanite_eligible(self, object)
            && surface
                .is_none_or(|slot| !self.surfaces[slot].mirror && !self.plants.contains_key(&slot))
            && (self.terrain_prototypes[id] == usize::MAX || self.fixed_scenery[id].is_some())
    }

    /// Register a model's baked alternatives after the game identifies static
    /// placements. Supply only fixed (source instance, draw) pairs in mapping.
    /// The proxy meshes are never added to the shadow or GI scene.
    pub fn add_object_levels(
        &mut self,
        source: &GltfScene,
        mapping: &[(usize, usize)],
        levels: &ObjectLevels,
    ) -> usize {
        let Some(base) = mapping.iter().map(|&(_, id)| id).min() else {
            return 0;
        };
        let mut draws = vec![Vec::new(); source.instances.len()];
        for &(instance, id) in mapping {
            if let Some(list) = draws.get_mut(instance) {
                list.push(id);
            }
        }
        let first_proxy = self.objects.len();
        let mut alternatives = vec![vec![]; levels.proxies.instances.len()];
        let mut invalid = HashSet::new();
        for (node, id) in self.terrain_level_draws(&levels.proxies) {
            self.objects[id].hidden = true;
            if levels.proxies.instances[node].skin.is_some()
                || !crate::nanite_world::object_is_nanite_eligible(self, &self.objects[id])
            {
                invalid.insert(node);
            }
            alternatives[node].push(id - base);
        }
        // Even a single baked mesh is an instance batch. A cooked DAG must
        // follow the same submission path as other fixed terrain primitives.
        self.fixed_scenery.resize(self.objects.len(), None);
        self.terrain_prototypes
            .resize(self.objects.len(), usize::MAX);
        for id in first_proxy..self.objects.len() {
            self.terrain_prototypes[id] = id;
        }
        let resolve = |t: &ObjectTemplate| -> Levels {
            t.levels
                .iter()
                .filter_map(|&(threshold, node)| {
                    let ids = alternatives.get(node)?;
                    (!ids.is_empty() && !invalid.contains(&node)).then(|| (threshold, ids.clone()))
                })
                .collect()
        };
        let single: HashMap<_, _> = levels
            .templates
            .iter()
            .filter(|t| t.members.len() == 1)
            .map(|t| (t.members[0].0.as_str(), resolve(t)))
            .collect();
        let mut parts: Vec<_> = source
            .instances
            .iter()
            .zip(draws)
            .map(|(instance, ids)| {
                let levels = single.get(instance.node_name.as_deref()?)?;
                if levels.is_empty() || instance.skin.is_some() || ids.is_empty() {
                    return None;
                }
                // A building may have a single placement. Promote all of its
                // static material draws together, or leave the entire object alone.
                if !ids.iter().all(|&id| self.can_use_levels(id)) {
                    return None;
                }
                for &id in &ids {
                    if self.terrain_prototypes[id] == usize::MAX {
                        self.terrain_prototypes[id] = id;
                        self.fix_terrain_placement(id);
                    }
                }
                Some(Part {
                    levels: levels.clone(),
                    draws: ids.into_iter().map(|id| id - base).collect(),
                })
            })
            .collect();
        let mut groups = Vec::new();
        for t in levels.templates.iter().filter(|t| t.members.len() > 1) {
            let levels = resolve(t);
            if !levels.is_empty() {
                find_groups(source, &mut parts, t, &levels, &mut groups);
            }
        }
        let assemblies = groups.len();
        groups.extend(parts.into_iter().flatten().map(|part| Group {
            levels: Arc::default(),
            parts: vec![part],
        }));
        let count = groups.iter().map(|g| g.parts.len()).sum::<usize>();
        self.scenery.take();
        self.scenery_revision = Arc::default();
        self.dormant = None;
        if count != 0 {
            self.object_levels.push(Layout {
                base,
                len: self.objects.len() - base,
                first_proxy: first_proxy - base,
                groups: groups.into(),
            });
            eprintln!(
                "genos-render: bound {count} fixed prop placements in {assemblies} assemblies"
            );
        }
        count
    }

    pub(crate) fn level_template(&self, index: usize) -> bool {
        self.object_levels
            .iter()
            .any(|l| (l.base + l.first_proxy..l.base + l.len).contains(&index))
    }

    pub(crate) fn transfer_levels(
        &mut self,
        old: &mut Self,
        range: &std::ops::Range<usize>,
        start: usize,
    ) {
        old.object_levels.retain_mut(|layout| {
            let end = layout.base + layout.len;
            if layout.base >= range.end {
                layout.base -= range.len();
                return true;
            }
            if end <= range.start {
                return true;
            }
            if layout.base >= range.start && end <= range.end {
                let mut moved = layout.clone();
                moved.base = start + layout.base - range.start;
                self.object_levels.push(moved);
            }
            false
        });
    }
}
