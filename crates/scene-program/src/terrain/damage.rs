mod cuts;
use std::collections::BTreeMap;

use genos_render::{DrawKind, Object, World};
use genos_terrain::collision::{Obstacles, Piece};

#[derive(Default)]
pub(super) struct Damage {
    cuts: cuts::Cuts,
    structures: BTreeMap<String, Structure>,
    revision: u64,
    moving: bool,
    fragments: Vec<Fragment>,
}

struct Fragment {
    index: usize,
    id: usize,
    structure: String,
    panel: String,
    center: [f32; 3],
    half: [f32; 3],
}

impl Fragment {
    fn update(&self, object: &mut Object, obstacles: &Obstacles, changed: bool) {
        if changed && !self.structure.is_empty() {
            object.hidden = !obstacles.split_panel(&self.structure, &self.panel)
                || obstacles.pulverized(self.id);
        }
        if object.hidden {
            return;
        }
        let DrawKind::Mesh { pose, .. } = &mut object.kind else {
            return;
        };
        match obstacles.fragment_pose(self.id) {
            Some(matrix) => *pose = matrix.cols,
            None if changed => *pose = genos_scene::Mat4::IDENTITY.cols,
            None => return,
        }
        let mut center = [0.; 3];
        let mut half = [0.; 3];
        for axis in 0..3 {
            center[axis] = pose[12 + axis];
            for i in 0..3 {
                center[axis] += pose[4 * i + axis] * self.center[i];
                half[axis] += pose[4 * i + axis].abs() * self.half[i];
            }
        }
        object.bounds.center = center;
        object.bounds.half = half;
    }
}

enum Stage {
    Intact(String),
    Debris(String),
    Rubble,
}

impl Stage {
    fn parse(name: &str) -> Option<(String, Self)> {
        if let Some(part) = Piece::from_node(name) {
            return Some((part.structure, Self::Intact(part.piece)));
        }
        let mut fields = name.strip_prefix("damage.")?.split('.');
        let structure = fields.next().filter(|s| !s.is_empty())?;
        let piece = fields.next().filter(|s| !s.is_empty())?;
        let stage = match (piece, fields.next()?, fields.next()) {
            // Cosmetic nodes share the solid's state. The optional final
            // field lets exporters keep each child name unique.
            (_, "intact", None) => Self::Intact(piece.to_owned()),
            (_, "intact", Some(label))
                if !matches!(label, "" | "solid" | "shard" | "deck" | "walk" | "ground")
                    && fields.next().is_none() =>
            {
                Self::Intact(piece.to_owned())
            }
            ("pile", "rubble", None) => Self::Rubble,
            (_, "debris", None) => Self::Debris(piece.to_owned()),
            _ => return None,
        };
        Some((structure.to_owned(), stage))
    }
}

struct Draw {
    index: usize,
    stage: Stage,
    rest_y: f32,
    center_y: f32,
}

impl Draw {
    fn lower(&self, object: &mut Object, distance: f32) {
        if let DrawKind::Mesh { pose, .. } = &mut object.kind {
            pose[13] = self.rest_y - distance;
            object.bounds.center[1] = self.center_y - distance;
        }
    }
}

struct Structure {
    draws: Vec<Draw>,
    bottom: f32,
    top: f32,
    rubble_top: f32,
    fall_seconds: Option<f32>,
}

impl Damage {
    pub(super) fn add_model(
        &mut self,
        world: &mut World,
        model: &genos_load::GltfScene,
        first: usize,
        obstacles: &Obstacles,
        stream: bool,
        mut bind_child: impl FnMut(usize, usize),
    ) -> Vec<(usize, usize)> {
        let mut fixed = Vec::new();
        for (instance, index) in world.terrain_parts(model, stream) {
            let name = model.instances[instance]
                .node_name
                .as_deref()
                .unwrap_or_default();
            let loose = name.starts_with("loose.");
            if loose && !name.contains('~') {
                world.objects[index].hidden = true;
                continue;
            }
            if let Some(id) = obstacles.fragment_id(name) {
                let mut keys = name.split('.');
                let structure = keys.nth(1).unwrap_or_default().to_owned();
                let panel = keys
                    .next()
                    .unwrap_or_default()
                    .split('~')
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let obj = &mut world.objects[index];
                obj.hidden = !loose;
                self.fragments.push(Fragment {
                    index: index - first,
                    id,
                    structure: if loose { String::new() } else { structure },
                    panel,
                    center: obj.bounds.center,
                    half: obj.bounds.half,
                });
                continue;
            }
            let Some((structure, stage)) = model.instances[instance]
                .node_name
                .as_deref()
                .and_then(Stage::parse)
            else {
                bind_child(instance, index - first);
                world.fix_terrain_placement(index);
                fixed.push((instance, index));
                continue;
            };
            let object = &mut world.objects[index];
            let DrawKind::Mesh { pose, .. } = &object.kind else {
                continue;
            };
            let group = self
                .structures
                .entry(structure)
                .or_insert_with(|| Structure {
                    draws: Vec::new(),
                    bottom: f32::INFINITY,
                    top: f32::NEG_INFINITY,
                    rubble_top: f32::NEG_INFINITY,
                    fall_seconds: None,
                });
            let center_y = object.bounds.center[1];
            let half = object.bounds.half[1];
            group.bottom = group.bottom.min(center_y - half);
            group.top = group.top.max(center_y + half);
            if matches!(stage, Stage::Rubble) {
                group.rubble_top = group.rubble_top.max(center_y + half);
            }
            object.hidden = !matches!(stage, Stage::Intact(_));
            group.draws.push(Draw {
                index: index - first,
                stage,
                rest_y: pose[13],
                center_y,
            });
        }
        fixed
    }

    pub(super) fn cache_fragments(&self, world: &mut World, first: usize) {
        if !self.fragments.is_empty() {
            world.set_dormant_fragments(self.fragments.iter().map(|f| first + f.index));
        }
    }

    pub(super) fn sync(&mut self, obstacles: &Obstacles, scenery: &mut [Object], dt: f32) -> bool {
        if self.structures.is_empty() && self.fragments.is_empty() {
            return false;
        }
        let revision = obstacles.damage_revision();
        let changed = revision != self.revision;
        let active = obstacles.loose_stats().1 > 0;
        if !active && !changed && !self.moving {
            return false;
        }
        self.revision = revision;
        self.moving = active || obstacles.rubble_stats().1 > 0;
        for fragment in &self.fragments {
            if changed
                && !fragment.structure.is_empty()
                && obstacles.split_panel(&fragment.structure, &fragment.panel)
            {
                self.cuts.apply(
                    fragment.index,
                    &mut scenery[fragment.index].kind,
                    obstacles,
                    &fragment.structure,
                    &fragment.panel,
                );
            }
            fragment.update(&mut scenery[fragment.index], obstacles, changed);
        }
        for (name, group) in &mut self.structures {
            if changed {
                group.refresh(name, obstacles, scenery);
                for draw in &group.draws {
                    if let Stage::Intact(id) = &draw.stage {
                        self.cuts.apply(
                            draw.index,
                            &mut scenery[draw.index].kind,
                            obstacles,
                            name,
                            id,
                        );
                    }
                }
            }
            self.moving |= group.advance(scenery, dt);
        }
        changed
    }
}

impl Structure {
    fn refresh(&mut self, name: &str, obstacles: &Obstacles, scenery: &mut [Object]) {
        let collapsed = obstacles.is_collapsed(name);
        if collapsed {
            self.fall_seconds.get_or_insert(0.);
        } else {
            self.fall_seconds = None;
        }
        for draw in &self.draws {
            let object = &mut scenery[draw.index];
            object.hidden = match &draw.stage {
                Stage::Intact(id) => {
                    obstacles.was_broken(name, id) || obstacles.split_panel(name, id)
                }
                Stage::Debris(id) => {
                    collapsed || !obstacles.was_broken(name, id) || obstacles.split_panel(name, id)
                }
                Stage::Rubble => !collapsed || obstacles.has_fragments(name),
            };
            if !collapsed {
                draw.lower(object, 0.);
            }
        }
    }

    fn advance(&mut self, scenery: &mut [Object], dt: f32) -> bool {
        let Some(time) = &mut self.fall_seconds else {
            return false;
        };
        *time += dt.max(0.);
        let drop = 0.5 * 9.81 * time.powi(2);
        let height = self.top - self.bottom;
        let settled = drop >= height;
        for draw in &self.draws {
            let object = &mut scenery[draw.index];
            if object.hidden {
                continue;
            }
            match draw.stage {
                Stage::Intact(_) if settled => object.hidden = true,
                Stage::Intact(_) => draw.lower(object, drop),
                Stage::Rubble => {
                    let buried = (1. - drop / height).max(0.);
                    draw.lower(object, buried * (self.rubble_top - self.bottom));
                }
                Stage::Debris(_) => {}
            }
        }
        !settled
    }
}

impl super::Stream {
    pub(crate) fn piece_draws(&self, structure: &str) -> Vec<(&str, usize)> {
        let first = self.base - self.models;
        self.damage
            .structures
            .get(structure)
            .into_iter()
            .flat_map(|group| &group.draws)
            .filter_map(|draw| match &draw.stage {
                Stage::Intact(name) => Some((name.as_str(), first + draw.index)),
                _ => None,
            })
            .collect()
    }
}
