//! An upright tree shares the species batch. Only a struck tree needs a
//! separate skinned draw. Damage belongs to its world placement, not a tile.
use super::*;
use genos_foliage::grass::{Clump, TREE_RADIUS_M};
use genos_render::foliage::PlantMesh;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Key = ([u32; 4], Arc<str>);
pub(super) type Poses = BTreeMap<Key, Tree>;
const CONTACT: f32 = 128.;

fn key(c: &Clump) -> Key {
    (
        [c.root.x, c.root.z, c.height, c.yaw].map(f32::to_bits),
        c.mesh.clone().expect("tree species"),
    )
}

struct Active {
    index: usize,
    tree: Tree,
    draw: Option<TreeDraw>,
}

#[derive(Default)]
pub(super) struct Forest {
    pub ids: Vec<String>,
    meshes: BTreeMap<String, Arc<PlantMesh>>,
    draw: GrassDraw,
    plants: Vec<Clump>,
    active: Vec<Active>,
    saved: Poses,
    spare: Vec<TreeDraw>,
    center: Option<[f32; 2]>,
}

impl Forest {
    pub fn configure(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Ok(());
        }
        let json = genos_json::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
        if let Some(ids) = json.get("trees") {
            for value in ids.as_array().ok_or("expected trees array in flora palette")? {
                let id = value
                    .as_str()
                    .filter(|s| s.ends_with(".glb"))
                    .ok_or("expected tree mesh path")?;
                self.ids.push(id.into());
            }
        }
        Ok(())
    }

    pub fn register(&mut self, id: &str, mesh: PlantMesh) -> Result<(), String> {
        self.draw.register_mesh(id, mesh)?;
        self.meshes.insert(
            id.into(),
            Arc::new(self.draw.normalized_mesh(id).ok_or("missing tree mesh")?),
        );
        Ok(())
    }

    pub fn has(&self, id: &str) -> bool {
        self.meshes.contains_key(id)
    }
    pub fn trees(&self) -> impl Iterator<Item = &Tree> {
        self.active.iter().map(|p| &p.tree)
    }
    pub fn trees_mut(&mut self) -> impl Iterator<Item = &mut Tree> {
        self.active.iter_mut().map(|p| &mut p.tree)
    }
    pub fn snapshot(&self) -> Poses {
        let mut saved = self.saved.clone();
        for p in &self.active {
            saved.insert(key(&self.plants[p.index]), p.tree.clone());
        }
        saved
    }
    fn release(&mut self, world: &mut World) {
        for p in self.active.drain(..) {
            if let Some(mut d) = p.draw {
                d.release(world);
                self.spare.push(d);
            }
            if p.tree.segments().iter().any(|s| s.damage > 0.) {
                self.saved.insert(key(&self.plants[p.index]), p.tree);
            }
        }
    }
    pub fn restore(&mut self, world: &mut World, saved: Poses) {
        self.release(world);
        self.saved = saved;
        self.center = None;
    }

    pub fn follow(&mut self, world: &mut World, grass: &Grass, ground: &Ground, eye: [f32; 3], force: bool) {
        if self.meshes.is_empty() {
            return;
        }
        let [x, y, z] = eye;
        if !force && self.center.is_some_and(|[a, b]| (a - x).hypot(b - z) < 16.) {
            return;
        }
        self.center = Some([x, z]);
        let mut old = BTreeMap::new();
        for p in self.active.drain(..) {
            old.insert(key(&self.plants[p.index]), p);
        }
        self.plants.clear();
        for mut c in grass.painted_trees([x, z], TREE_RADIUS_M) {
            let Some(h) = ground.height([c.root.x, y, c.root.z]) else {
                continue;
            };
            c.root.y = h;
            let k = key(&c);
            let prior = old.remove(&k);
            let damaged = prior.as_ref().is_some_and(|p| p.draw.is_some()) || self.saved.contains_key(&k);
            if damaged || (c.root.x - x).hypot(c.root.z - z) <= CONTACT {
                let mut p = prior.unwrap_or_else(|| Active {
                    index: 0,
                    draw: None,
                    tree: self
                        .saved
                        .remove(&k)
                        .unwrap_or_else(|| Tree::new(c.root, c.height, k.0[0] ^ k.0[1].rotate_left(16))),
                });
                p.index = self.plants.len();
                p.tree.set_root_height(h);
                self.active.push(p);
            }
            self.plants.push(c);
        }
        for (k, p) in old {
            if let Some(mut d) = p.draw {
                d.release(world);
                self.spare.push(d);
            }
            if p.tree.segments().iter().any(|s| s.damage > 0.) {
                self.saved.insert(k, p.tree);
            }
        }
        self.sync(world, true);
    }
    pub fn rebind(&mut self, world: &mut World) {
        self.draw.reset_slots();
        self.spare.clear();
        for p in &mut self.active {
            p.draw = None;
        }
        self.sync(world, true);
    }
    pub fn sync(&mut self, world: &mut World, mut upload: bool) {
        for p in &mut self.active {
            if let Some(draw) = &mut p.draw {
                draw.sync(world, &p.tree);
            } else if p.tree.segments().iter().any(|s| s.damage > 0.) {
                let c = &self.plants[p.index];
                let mesh = self.meshes[c.mesh.as_deref().expect("tree species")].clone();
                p.draw = Some(if let Some(mut d) = self.spare.pop() {
                    d.replant_plant(world, &p.tree, mesh, c.yaw, c.height);
                    d
                } else {
                    TreeDraw::new_plant(world, &p.tree, mesh, c.yaw, c.height)
                });
                upload = true;
            }
        }
        if upload {
            let omit: BTreeSet<_> = self
                .active
                .iter()
                .filter(|p| p.draw.is_some())
                .map(|p| p.index)
                .collect();
            self.draw.replant_trees(
                world,
                self.plants
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| (!omit.contains(&i)).then_some(c)),
            );
        }
    }
}
