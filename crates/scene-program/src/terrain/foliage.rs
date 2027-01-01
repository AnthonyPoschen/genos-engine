mod canopy;
mod forest;
mod layers;
mod prefetch;
use super::Ground;
use genos_debug::foliage::{count, read_vec, stats, update_wind};
use genos_foliage::{
    grass::{Grass, Stroke},
    tree::Tree,
    Contact, Wind,
};
use genos_json::{bool, float, object, Value};
use genos_math::Vec3;
use genos_render::{
    foliage::{CanopyDraw, GrassDraw, TreeDraw},
    World,
};
use genos_scene_lib::{TerrainFoliage, TerrainTree};
use std::path::{Path, PathBuf};
use std::time::Instant;

struct Planted {
    spec: TerrainTree,
    state: Option<TreeState>,
}

struct TreeState {
    tree: Tree,
    draw: Option<TreeDraw>,
}

struct Snapshot {
    painted: forest::Poses,
    grass: Grass,
    trees: Vec<Option<Tree>>,
    wind: Wind,
    time_s: f32,
}

impl Planted {
    fn plant(&mut self, world: &mut World, y: f32, spare: &mut Vec<TreeDraw>) {
        let TerrainTree { x, z, height, seed } = self.spec;
        let state = self.state.get_or_insert_with(|| TreeState {
            tree: Tree::new(Vec3::new(x, y, z), height, seed),
            draw: None,
        });
        state.tree.set_root_height(y);
        if let Some(draw) = &mut state.draw {
            draw.sync(world, &state.tree);
        } else if let Some(mut draw) = spare.pop() {
            draw.replant(world, &state.tree);
            state.draw = Some(draw);
        } else {
            state.draw = Some(TreeDraw::new(world, &state.tree));
        }
    }
}

#[derive(Default)]
pub(crate) struct Foliage {
    pub(super) layers: layers::Layers,
    forest: forest::Forest,
    canopy: CanopyDraw,
    canopy_count: usize,
    canopy_stream: canopy::Stream,
    prefetch: prefetch::Prefetch,
    grass_focal_px: f32,
    floor: f32,
    eye: [f32; 3],
    on_floor: bool,
    pub(crate) wind: Wind,
    pub(crate) time_s: f32,
    step_us: f64,
    snapshot: Option<Box<Snapshot>>,
    trees: Vec<Planted>,
    resident: Vec<(usize, f32)>,
    spare: Vec<TreeDraw>,
    pub(crate) grass: Grass,
    draw: GrassDraw,
    scene_dir: PathBuf,
    paint_file: Option<PathBuf>,
}

impl Foliage {
    pub(super) fn new(dir: &Path, name: &str) -> Result<Self, String> {
        let mut foliage = Self { scene_dir: dir.to_owned(), ..Self::default() };
        foliage.forest.configure(&dir.join(format!("{name}.flora.json")))?;
        Ok(foliage)
    }

    pub(super) fn load(
        &mut self,
        spec: &TerrainFoliage,
        eye: [f32; 3],
        ground: &mut Ground,
        world: &mut World,
        history: Option<&Value>,
    ) -> Result<(), String> {
        self.paint_file = spec.grass.as_ref().map(|path| self.scene_dir.join(path));
        self.floor = eye[1];
        self.eye = eye;
        self.on_floor = true;
        self.canopy_stream = canopy::Stream::default();
        self.prefetch.invalidate();
        self.grass = Grass::terrain(Vec3::new(eye[0], eye[1], eye[2]));
        self.grass.set_tree_meshes(self.forest.ids.clone());
        self.wind = spec.wind.unwrap_or_default();
        if let Some(json) = history {
            self.restore(ground, world, json)?;
        }
        self.trees = spec.trees.iter().map(|&spec| Planted { spec, state: None }).collect();
        self.project_trees(ground, world);
        Ok(())
    }

    fn project_trees(&mut self, ground: &Ground, world: &mut World) {
        // Free evicted draws first so new arrivals can reuse them in either travel direction.
        self.resident.clear();
        for (id, tree) in self.trees.iter_mut().enumerate() {
            if let Some(y) = ground.height([tree.spec.x, self.floor, tree.spec.z]) {
                self.resident.push((id, y));
            } else if let Some(mut draw) = tree.state.as_mut().and_then(|s| s.draw.take()) {
                draw.release(world);
                self.spare.push(draw);
            }
        }
        for &(id, y) in &self.resident {
            self.trees[id].plant(world, y, &mut self.spare);
        }
    }

    pub(super) fn reproject(
        &mut self,
        ground: &Ground,
        world: &mut World,
        changed: &[(usize, super::Cell)],
    ) -> Result<(), String> {
        self.prefetch.terrain_changed();
        let regions: Vec<_> = changed
            .iter()
            .map(|&(source, cell)| {
                let spacing = ground.sources[source].spacing(ground.spacing_m);
                let lo = genos_terrain::cell_origin_m(cell, spacing);
                (lo, lo.map(|v| v + genos_terrain::cell_m(spacing)))
            })
            .collect();
        let before = self.grass.clump_revision();
        if !self.grass.strokes().is_empty()
            && self.grass.reproject_changed(
                |x, z| ground.height([x, self.floor, z]),
                |min, max| {
                    regions
                        .iter()
                        .any(|(lo, hi)| min[0] <= hi[0] && min[1] <= hi[1] && max[0] >= lo[0] && max[1] >= lo[1])
                },
            )?
            && self.grass.clump_revision() != before
        {
            self.bind_grass(world);
        }
        // Half of the drainage grid plus the maximum centre snap.
        let intersects = regions.iter().any(|(lo, hi)| {
            [self.eye[0], self.eye[2]].iter().enumerate()
                .all(|(i, v)| *v + 224. >= lo[i] && *v - 224. <= hi[i])
        });
        if self.on_floor && intersects {
            world.update_runoff(self.eye, true, |x, z| ground.terrain_height([x, self.floor, z]));
        }
        self.project_trees(ground, world);
        self.project_forest(world, ground, true);
        Ok(())
    }

    pub(super) fn rebind(&mut self, world: &mut World, ground: &Ground) {
        self.layers.rebind(world);
        self.canopy.reset_slots();
        self.project_canopy(world, ground, true);
        self.forest.rebind(world);
        self.draw.reset_slots();
        self.replant(world, ground);
        self.spare.clear();
        for state in self.trees.iter_mut().filter_map(|p| p.state.as_mut()) {
            if state.draw.is_some() {
                state.draw = Some(TreeDraw::new(world, &state.tree));
            }
        }
    }

    pub(super) fn follow(&mut self, eye: [f32; 3], ground: &Ground, world: &mut World) -> Result<(), String> {
        let [x, y, z] = self.eye;
        self.eye = eye;
        self.project_forest(world, ground, false);
        let on_floor = ground
            .sources
            .iter()
            .any(|s| s.spec.active_y.contains(&self.floor) && s.spec.active_y.contains(&eye[1]));
        if on_floor != self.on_floor {
            self.on_floor = on_floor;
            self.draw.set_hidden(world, !on_floor);
            self.canopy.set_hidden(world, !on_floor);
            self.set_cover(world);
        }
        if on_floor {
            world.update_runoff(eye, false, |x, z| ground.terrain_height([x, self.floor, z]));
        }
        let before = self.grass.clump_revision();
        let groups = self.prefetch.follow(
            &mut self.grass, &self.draw, ground, self.floor,
            [Vec3::new(x, y, z), Vec3::new(eye[0], eye[1], eye[2])], world,
        )?;
        if let Some(groups) = groups {
            self.grass_focal_px = world.vegetation_focal_px;
            self.draw.install(world, &self.grass, groups);
            self.draw.set_hidden(world, !self.on_floor);
        } else if self.grass.clump_revision() != before
            || (world.vegetation_focal_px - self.grass_focal_px).abs() >= 0.05 * world.vegetation_focal_px
        {
            self.bind_grass(world);
        }
        Ok(())
    }

    fn project_forest(&mut self, world: &mut World, ground: &Ground, force: bool) {
        self.project_canopy(world, ground, force);
        self.forest.follow(
            world,
            &self.grass,
            ground,
            [self.eye[0], self.floor, self.eye[2]],
            force,
        );
    }

    fn project_canopy(&mut self, world: &mut World, ground: &Ground, force: bool) {
        let [x, y, z] = self.eye;
        let view = canopy::View {
            eye: Vec3::new(x, y, z),
            focal: world.vegetation_focal_px,
            horizon: world.terrain_horizon_m,
        };
        let Some((done, patches)) = self.canopy_stream.update(&self.grass, view, force) else {
            return;
        };
        let eye = done.eye;
        self.canopy_count = patches.len();
        self.canopy.replant(world, &patches, eye, |x, z| {
            ground.height([x, self.floor, z])
        });
        self.canopy.set_hidden(world, !self.on_floor);
    }

    fn set_cover(&self, world: &mut World) {
        if self.on_floor {
            world.set_painted_cover(&self.grass);
        } else {
            world.set_grass_cover(&[]);
        }
    }

    fn replant(&mut self, world: &mut World, ground: &Ground) {
        self.prefetch.invalidate();
        self.set_cover(world);
        world.update_runoff(self.eye, false, |x, z| ground.terrain_height([x, self.floor, z]));
        self.bind_grass(world);
    }

    fn bind_grass(&mut self, world: &mut World) {
        self.grass_focal_px = world.vegetation_focal_px;
        self.draw.replant(world, &self.grass);
        self.draw.set_hidden(world, !self.on_floor);
    }

    fn ensure_meshes<'a>(&mut self, ids: impl Iterator<Item = &'a str>) -> Result<(), String> {
        for id in ids {
            if self.forest.ids.iter().any(|tree| tree == id) {
                if !self.forest.has(id) {
                    let mesh = super::imported_plants::brush_mesh(&self.scene_dir, id)?;
                    self.forest.register(id, mesh)?;
                }
            } else if !self.draw.has_mesh(id) {
                super::imported_plants::brush_mesh(&self.scene_dir, id)
                    .and_then(|mesh| self.draw.register_mesh(id, mesh))
                    .map_err(|e| format!("grass mesh {id}: {e}"))?;
            }
        }
        Ok(())
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        let path = self.paint_file.as_ref().ok_or("no terrain-grass file configured")?;
        if !path.is_file() {
            return Err(format!("missing terrain-grass file {}", path.display()));
        }
        genos_load::write_atomic(path, genos_json::encode(&self.grass.to_json()).as_bytes())
            .map_err(|e| format!("terrain-grass {}: {e}", path.display()))
    }

    pub(crate) fn restore(&mut self, ground: &mut Ground, world: &mut World, json: &Value) -> Result<(), String> {
        let grass = Grass::terrain_from_json_with_trees(
            json,
            Vec3::new(self.eye[0], self.eye[1], self.eye[2]),
            self.forest.ids.clone(),
            |x, z| ground.height([x, self.floor, z]),
        )?;
        self.ensure_meshes(grass.procedural_mesh_ids())?;
        self.draw.load_details(grass.detail_meshes(), |id| {
            super::imported_plants::brush_mesh(&self.scene_dir, id)
        })?;
        self.layers.sync(&self.scene_dir, ground, world, self.eye, grass.planted_instances())?;
        self.grass = grass;
        self.replant(world, ground);
        self.project_forest(world, ground, true);
        Ok(())
    }

    pub(crate) fn paint_json(&mut self, ground: &mut Ground, world: &mut World, value: &Value) -> Result<(), String> {
        if value.get("plants").is_some() {
            let mut grass = self.grass.clone();
            grass.apply_json(value, |x, z| ground.height([x, self.floor, z]))?;
            self.layers.sync(&self.scene_dir, ground, world, self.eye, grass.planted_instances())?;
            self.grass = grass;
            self.replant(world, ground);
            self.project_canopy(world, ground, true);
            return Ok(());
        }
        if value.get("polygon").is_none() {
            let [x, z] = Stroke::from_json(value)?.center;
            ground
                .height([x, self.floor, z])
                .ok_or("grass brush needs resident terrain")?;
        }
        let ids = self.grass.stroke_meshes(value)?;
        self.ensure_meshes(ids.iter().map(String::as_str))?;
        if let Some(name) = value.get("template").and_then(Value::as_str) {
            self.draw.load_details(self.grass.template_detail_meshes(name), |id| {
                super::imported_plants::brush_mesh(&self.scene_dir, id)
            })?;
        }
        self.grass.apply_json(value, |x, z| ground.height([x, self.floor, z]))?;
        self.replant(world, ground);
        self.project_forest(world, ground, true);
        Ok(())
    }

    pub(crate) fn paint(
        &mut self,
        ground: &Ground,
        world: &mut World,
        stroke: Stroke,
        mix: Vec<(String, u32)>,
        litter: bool,
    ) -> Result<(), String> {
        let [x, z] = stroke.center;
        ground
            .height([x, self.floor, z])
            .ok_or("grass brush needs resident terrain")?;
        self.ensure_meshes(mix.iter().map(|(id, _)| id.as_str()))?;
        self.grass
            .apply_ground(stroke, mix, litter, |x, z| ground.height([x, self.floor, z]))?;
        self.replant(world, ground);
        self.project_forest(world, ground, true);
        Ok(())
    }

    pub(crate) fn plant(
        &mut self,
        ground: &Ground,
        world: &mut World,
        spec: TerrainTree,
    ) -> Result<usize, String> {
        let y = ground
            .height([spec.x, self.floor, spec.z])
            .ok_or("tree needs resident terrain")?;
        let mut tree = Planted { spec, state: None };
        tree.plant(world, y, &mut self.spare);
        let id = self.trees.len();
        self.trees.push(tree);
        self.resident.push((id, y));
        self.snapshot = None;
        Ok(id)
    }

    pub(crate) fn tree(&self, id: usize) -> Option<&Tree> {
        if let Some(i) = id.checked_sub(self.trees.len()) {
            return self.forest.trees().nth(i);
        }
        let state = self.trees.get(id)?.state.as_ref()?;
        state.draw.as_ref().map(|_| &state.tree)
    }

    pub(crate) fn trees(&self) -> impl Iterator<Item = &Tree> {
        self.resident
            .iter()
            .filter_map(|&(id, _)| self.tree(id))
            .chain(self.forest.trees())
    }

    pub(crate) fn hit(&mut self, world: &mut World, id: usize, point: Vec3, impulse: Vec3) -> Option<usize> {
        if let Some(i) = id.checked_sub(self.trees.len()) {
            let joint = self.forest.trees_mut().nth(i)?.hit(point, impulse)?;
            self.forest.sync(world, false);
            return Some(joint);
        }
        let state = self.trees.get_mut(id)?.state.as_mut()?;
        let draw = state.draw.as_mut()?;
        let index = state.tree.hit(point, impulse)?;
        draw.sync(world, &state.tree);
        Some(index)
    }

    pub(crate) fn resident_trees(&mut self) -> Vec<&mut Tree> {
        self.trees
            .iter_mut()
            .filter_map(|tree| tree.state.as_mut())
            .filter(|state| state.draw.is_some())
            .map(|state| &mut state.tree)
            .chain(self.forest.trees_mut())
            .collect()
    }

    pub(crate) fn step<'a>(&mut self, world: &mut World, steps: impl IntoIterator<Item = (f32, &'a [Contact])>) {
        self.advance(world, steps, true);
    }

    pub(crate) fn step_wheels<'a>(
        &mut self,
        world: &mut World,
        steps: impl IntoIterator<Item = (f32, &'a [Contact])>,
    ) {
        self.advance(world, steps, false);
    }

    fn advance<'a>(
        &mut self,
        world: &mut World,
        steps: impl IntoIterator<Item = (f32, &'a [Contact])>,
        touch_trees: bool,
    ) {
        let start = Instant::now();
        let mut advanced = false;
        for (dt, contacts) in steps {
            if !dt.is_finite() || dt <= 0.0 {
                continue;
            }
            for state in self
                .trees
                .iter_mut()
                .filter_map(|p| p.state.as_mut())
                .filter(|s| s.draw.is_some())
            {
                // A vehicle already solved the chassis against the wood.
                let load = if touch_trees { contacts } else { &[] };
                state.tree.step(dt, self.time_s, &self.wind, load);
            }
            for tree in self.forest.trees_mut() {
                tree.step(dt, self.time_s, &self.wind, if touch_trees { contacts } else { &[] });
            }
            let trees = self
                .trees
                .iter()
                .filter_map(|p| p.state.as_ref())
                .filter(|s| s.draw.is_some())
                .map(|s| &s.tree)
                .chain(self.forest.trees());
            self.grass.step_with_trees(dt, self.time_s, &self.wind, contacts, trees);
            self.time_s += dt;
            advanced = true;
        }
        if advanced {
            self.forest.sync(world, false);
            self.draw.sync(world, &self.grass);
            // Grass can skip physics on empty ground. Keep imported trees
            // moving on the scene clock even when grass.air() is stale.
            world.set_foliage_wind(self.time_s, &self.wind);
            for state in self.trees.iter_mut().filter_map(|p| p.state.as_mut()) {
                if let Some(draw) = &mut state.draw {
                    draw.sync(world, &state.tree);
                }
            }
        }
        self.step_us = start.elapsed().as_secs_f64() * 1e6;
    }

    fn restore_snapshot(&mut self, ground: &mut Ground, world: &mut World) -> Result<(), String> {
        let saved = self.snapshot.as_ref().ok_or("no foliage snapshot")?;
        let mut grass = saved.grass.clone();
        grass.reproject(|x, z| ground.height([x, self.floor, z]))?;
        grass.follow(Vec3::new(self.eye[0], self.eye[1], self.eye[2]), |x, z| {
            ground.height([x, self.floor, z])
        })?;
        self.layers.sync(&self.scene_dir, ground, world, self.eye, grass.planted_instances())?;
        self.grass = grass;
        self.forest.restore(world, saved.painted.clone());
        self.wind = saved.wind;
        self.time_s = saved.time_s;
        for (plant, original) in self.trees.iter_mut().zip(&saved.trees) {
            if let Some(state) = &mut plant.state {
                state.tree = original.clone().unwrap_or_else(|| {
                    let TerrainTree { x, z, height, seed } = plant.spec;
                    Tree::new(Vec3::new(x, 0., z), height, seed)
                });
            }
        }
        self.replant(world, ground);
        self.project_forest(world, ground, true);
        self.project_trees(ground, world);
        Ok(())
    }

    fn report(&self, index: usize, dump: bool) -> Value {
        let tree = self.tree(index);
        let mut report = stats(&self.grass, tree, &self.wind, self.time_s, dump);
        if let Value::Object(fields) = &mut report {
            let mut variants = [false; 256];
            let mut clumps = 0;
            for tuft in self.grass.clumps_for_view(self.grass_focal_px) {
                variants[usize::from(tuft.variant)] = true;
                clumps += 1;
            }
            fields.extend([
                ("planted_instances".into(), count(self.layers.instances.len())),
                ("canopy_patches".into(), count(self.canopy_count)),
                ("grass_prefetch_hits".into(), count(self.prefetch.hits)),
                ("grass_prefetch_misses".into(), count(self.prefetch.misses)),
                ("resident_clumps".into(), count(clumps)),
                ("resident_details".into(), count(self.grass.details().count())),
                (
                    "clump_variants".into(),
                    count(variants.iter().filter(|&&used| used).count()),
                ),
                ("tree".into(), count(index)),
                ("resident".into(), bool(tree.is_some())),
                ("trees".into(), count(self.trees.len() + self.forest.trees().count())),
                ("painted_trees".into(), count(self.forest.trees().count())),
                ("time_s".into(), float(self.time_s.into())),
                ("step_us".into(), float(self.step_us)),
            ]);
        }
        report
    }

    pub(crate) fn command(
        &mut self,
        ground: &mut Ground,
        world: &mut World,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let tree = match args.get("tree") {
            None => 0,
            Some(id) => id
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("expected a nonnegative tree index")?,
        };
        match name {
            "foliage_stats" => {}
            "foliage_wind" => update_wind(&mut self.wind, args)?,
            "foliage_paint" => self.paint_json(ground, world, args)?,
            "foliage_hit" => {
                let point = read_vec(args, "point")?;
                let impulse = read_vec(args, "impulse")?;
                let joint = self.hit(world, tree, point, impulse).ok_or("missed attached tree")?;
                return Ok(object([("joint", count(joint)), ("state", self.report(tree, false))]));
            }
            "foliage_snapshot" => {
                self.snapshot = Some(Box::new(Snapshot {
                    painted: self.forest.snapshot(),
                    grass: self.grass.clone(),
                    trees: self
                        .trees
                        .iter()
                        .map(|p| p.state.as_ref().map(|s| s.tree.clone()))
                        .collect(),
                    wind: self.wind,
                    time_s: self.time_s,
                }));
            }
            "foliage_restore" => self.restore_snapshot(ground, world)?,
            _ => return Err(format!("unknown command {name}")),
        }
        Ok(self.report(tree, args.get("dump").and_then(Value::as_bool).unwrap_or(false)))
    }
}
