//! Camera residency for height fields. Keep the object indices of placed
//! meshes stable when a row of terrain leaves the view.
mod children;
mod child_collision;
mod damage;
mod foliage;
mod imported_plants;
pub use imported_plants::brush_mesh;
pub(crate) mod grading;
mod inset;
mod project;
pub use project::ProjectTerrain;
mod refinement;
mod scenery;
mod survey;
pub use scenery::SceneryStats;
mod tessellation;
use super::Show;
use damage::Damage;
use foliage::Foliage;
use genos_render::{identity_pose, Bounds, DrawKind, Object, TerrainPatch, TerrainVertex, World};
use genos_scene_lib::{Entry, Kind, TerrainSource};
use genos_terrain::collision::Obstacles;
use genos_terrain::{Terrain, CELL_M};
use inset::{Grid, Inset};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{mpsc, Arc};
use tessellation::triangles;

type Cell = [i32; 2];
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    cell: Cell,
    step: u16,
    rim: [u16; 4],
}
impl Key {
    fn regional(source: usize, cell: Cell, camera: Cell) -> Self {
        let level = |[x, z]: Cell| match x.abs_diff(camera[0]).max(z.abs_diff(camera[1])) {
            0 | 1 => 1,
            NEAR_RADIUS => 4,
            3..=5 => 8,
            _ => 16,
        };
        let step = level(cell);
        // Both neighbours choose the same segments, even across source files.
        // Keep full edges where levels meet and on the sixteen-patch near cells.
        let [x, z] = cell;
        let rim = [[-1, 0], [0, 1], [1, 0], [0, -1]].map(|[dx, dz]| {
            let neighbour = [x.saturating_add(dx), z.saturating_add(dz)];
            if step > 4 && level(neighbour) == step { step } else { 1 }
        });
        Self { source, cell, step, rim }
    }

    fn nearby(self, sources: &[Source]) -> bool {
        self.step <= 4 || sources[self.source].inset.is_some()
    }
}
struct Source {
    data: Terrain,
    spec: Arc<TerrainSource>,
    inset: Option<Inset>,
}
type Tiles = BTreeMap<(usize, Cell), Arc<Grid>>;
#[derive(Default)]
struct Batch {
    tiles: Tiles,
    survey: BTreeMap<(usize, Cell), survey::Survey>,
    draws: Vec<(Key, Vec<Object>)>,
}
const PATCH: u16 = 64;
const SIDE: u16 = CELL_M / PATCH;
const PATCHES: usize = (SIDE * SIDE) as usize;
const NEAR_RADIUS: u32 = 2;
const NEAR_SLOTS: usize = (2 * NEAR_RADIUS + 1).pow(2) as usize;
const NEAR_BUDGET: u64 = 384 * 1024 * 1024;
const DISTANT_CELL_BUDGET: u64 = 384 * 1024;
const RADIUS: i32 = 14;
const WINDOW: usize = (2 * RADIUS + 1).pow(2) as usize;
const VIEW_SAMPLES: f32 = (RADIUS - 1) as f32 * CELL_M as f32;
// Level 15 covers 128 cells of 512 m per axis. Reserve the edge for neighbours.
const MAX_HORIZON_M: f32 = 125.0 * 512.0;
type Wanted = BTreeSet<Key>;

fn slot_start(i: usize, near: usize) -> usize {
    i.min(near) * PATCHES + i.saturating_sub(near)
}

struct Job {
    wanted: Wanted,
    rx: mpsc::Receiver<Result<Batch, String>>,
}

#[derive(Clone, Copy)]
struct TerrainSurface {
    id: usize,
    textured: bool,
}

pub(super) struct Ground {
    pub(super) obstacles: Arc<Obstacles>,
    sources: Arc<Vec<Source>>,
    grades: Arc<genos_terrain::grade::Grades>,
    spacing_m: f32,
    tiles: Tiles,
    survey: BTreeMap<(usize, Cell), survey::Survey>,
}

pub(super) struct Stream {
    pub(super) ground: Ground,
    pub(super) foliage: Foliage,
    children: children::Children,
    damage: Damage,
    scenery: Option<scenery::Residency>,
    textures: Option<genos_render::TextureStream>,
    shadows: Option<genos_render::ShadowStream>,
    base: usize,
    models: usize,
    surface: TerrainSurface,
    slots: Vec<Option<Key>>,
    // The corresponding slot owns this frame until the streamed cell is replaced.
    frames: Vec<genos_math::curvature::CellFrame>,
    near_slots: usize,
    eye: [f32; 3],
    pending: Option<Job>,
    detail: Vec<Key>,
    next: Vec<Key>,
    base_budget: u64,
}

fn cell_at(eye: [f32; 2], spacing_m: f32) -> Cell {
    genos_terrain::cell_at(eye[0], eye[1], spacing_m)
}

#[test]
fn terrain_cells_start_on_the_boundary_and_extend_east_and_south() {
    let width = f32::from(CELL_M) * 0.5;
    assert_eq!(cell_at([-0.01, 0.0], 0.5), [-1, 0]);
    assert_eq!(cell_at([-width, width], 0.5), [-1, 1]);
    assert_eq!(cell_at([-width - 0.01, width - 0.01], 0.5), [-2, 0]);
}

fn overlaps(a: &Source, b: &Source) -> bool {
    if a.spec.active_y.end <= b.spec.active_y.start || b.spec.active_y.end <= a.spec.active_y.start
    {
        return false;
    }
    let (a, b) = (&a.data, &b.data);
    (0..2).all(|i| {
        let first = i64::from(a.origin()[i]);
        let second = i64::from(b.origin()[i]);
        first < second + i64::from(b.cells()[i]) && second < first + i64::from(a.cells()[i])
    })
}

const VERTEX_BYTES: u64 = std::mem::size_of::<genos_render::TerrainVertex>() as u64;
// Give the first four mip levels wrapped texels for bilinear sampling at a repeat.
const DETAIL_GUTTER: u32 = 16;

fn geometry_bytes(object: &Object) -> u64 {
    match &object.kind {
        DrawKind::Mesh { vertices, .. } => u64::try_from(vertices.len()).unwrap_or(u64::MAX).saturating_mul(VERTEX_BYTES),
        DrawKind::Terrain { patch, .. } => patch.storage_bytes(),
        _ => 0,
    }
}

fn detail_surface(world: &mut World, image: &genos_load::Image, span_mm: u16) -> Option<usize> {
    let (width, height) = (image.width, image.height);
    let gutter = DETAIL_GUTTER.min(width).min(height);
    let (w, h) = (width + 2 * gutter, height + 2 * gutter);
    let mut pixels = Vec::with_capacity(usize::try_from(u64::from(w) * u64::from(h) * 4).ok()?);
    for y in 0..h {
        for x in 0..w {
            let col = (x + width - gutter) % width;
            let row = (y + height - gutter) % height;
            pixels.extend_from_slice(&image.pixel(col, row)?);
        }
    }
    let id = world.add_color_surface(w, h, pixels)?;
    // A legacy RGB detail image decodes with constant alpha. Only varying
    // alpha supplies relief, so ordinary grain keeps the cheaper path.
    let first = image.pixel(0, 0)?[3];
    if image.pixels.chunks_exact(4).any(|rgba| rgba[3] != first) {
        world.surfaces[id].set_height_span_mm(span_mm);
    }
    let rect = &mut world.surfaces[id].color;
    for i in 0..2 {
        let size = rect[i + 2];
        let pad = size * gutter / [w, h][i];
        rect[i] += pad;
        rect[i + 2] -= pad * 2;
    }
    Some(id)
}

#[test]
fn terrain_detail_uses_varying_alpha_for_relief_and_keeps_the_gutter_out_of_the_tile() {
    let mut world = super::loading_world();
    for (right, height) in [(255, false), (85, true)] {
        let image = genos_load::Image {
            width: 2,
            height: 1,
            pixels: vec![128, 128, 128, 255, 128, 128, 128, right],
        };
        let Some(id) = detail_surface(&mut world, &image, 48) else {
            panic!("valid terrain detail");
        };
        let surface = world.surfaces[id];
        assert_eq!(surface.material_flags & genos_render::MAT_DETAIL_HEIGHT != 0, height);
        if height {
            assert_eq!(surface.height_span_mm(), 48);
        }
        assert_eq!(surface.color[2..], [2, 1]);
    }
}

fn vacant() -> Object {
    Object {
        hidden: true,
        affects_light: false,
        bounds: Bounds {
            center: [0.0; 3],
            half: [0.0; 3],
        },
        kind: DrawKind::Mesh {
            vertices: Default::default(),
            normals: Default::default(),
            texcoords: Default::default(),
            colors: Default::default(),
            color: [1.0; 3],
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
        },
    }
}

impl super::App {
    pub(super) fn stream_terrain(&mut self, camera: &mut genos_scene::Camera) -> Result<(), String> {
        if let (Some(stream), Show::Still(world)) = (&mut self.terrain, &mut self.show) {
            stream.update(
                [camera.position.x, camera.position.y, camera.position.z],
                world,
            )?;
            camera.physics.terrain_frame = stream.frame_at(camera.position);
        }
        Ok(())
    }

    pub(super) fn terrain_mut(&mut self) -> Result<(&mut Stream, &mut World), String> {
        if self.loading() {
            return Err("scene is loading".into());
        }
        match (&mut self.terrain, &mut self.show) {
            (Some(stream), Show::Still(world)) => Ok((stream, world)),
            _ => Err("operation needs a terrain scene".into()),
        }
    }
}

fn load_model(dir: &Path, path: &str) -> Result<(genos_load::GltfScene, genos_load::SidecarLease), String> {
    let (mut model, lease) = genos_load::load_gltf_file_scoped(dir.join(path))
        .map_err(|e| format!("terrain model {path}: {e}"))?;
    genos_terrain::collision::prepare_model(&mut model)?;
    Ok((model, lease))
}

impl Stream {
    pub(super) fn frame_at(&self, p: genos_scene::Vec3) -> Option<genos_math::curvature::CellFrame> {
        for (source, s) in self.ground.sources.iter().enumerate().rev() {
            if !s.spec.active_y.contains(&p.y) { continue; }
            let cell = cell_at([p.x, p.z], s.spacing(self.ground.spacing_m));
            if let Some(i) = self.slots.iter().position(|k| k.is_some_and(|k| k.source == source && k.cell == cell)) {
                return Some(self.frames[i]);
            }
        }
        None
    }

    pub(super) fn scenery_stats(&self) -> Option<SceneryStats> {
        self.scenery.as_ref().map(|stream| stream.stats)
    }

    pub(super) fn sync_children(&self, world: &mut World) {
        self.children.sync(world, self.base - self.models);
    }

    pub(super) fn save_children(&mut self, dir: &Path, entry: &Entry, scene: &genos_scene::Scene) -> Result<(), String> {
        if let Kind::Terrain { models, .. } = &entry.kind {
            if self.children.changed(scene) {
                self.ground.obstacles = Arc::new(child_collision::rebuild(dir, models, scene, &self.foliage.layers.solids)?);
                self.ground.obstacles.set_grades(self.ground.grades.clone());
                self.children.committed(scene);
            }
        }
        Ok(())
    }

    pub(super) fn view_m(&self) -> f32 {
        VIEW_SAMPLES * self.ground.spacing_m
    }

    pub(super) fn grid_bounds(&self) -> impl Iterator<Item = ([i32; 2], [u32; 2])> + '_ {
        self.ground.sources.iter()
            .filter(|source| source.inset.is_none())
            .map(|source| (source.data.origin(), source.data.cells()))
    }

    pub(super) fn cell_m(&self) -> f32 {
        genos_terrain::cell_m(self.ground.spacing_m)
    }

    pub(super) fn open(
        root: &Path,
        entry: &Entry,
        world: &mut World,
        defaults: &mut genos_scene::Scene,
    ) -> Result<Option<Self>, String> {
        let Kind::Terrain {
            sources: specs,
            spacing_m,
            detail,
            models,
            scenery_cells,
            foliage,
            ..
        } = &entry.kind
        else {
            return Ok(None);
        };
        let dir = entry.path.as_deref().and_then(Path::parent).unwrap_or(root);
        let eye = entry.checkpoints[0].eye;
        let spacing_m = *spacing_m;
        let max_position_m = i32::MAX as f32 * f32::from(CELL_M) * spacing_m;
        if VIEW_SAMPLES * spacing_m <= genos_scene::CAMERA_NEAR || !max_position_m.is_finite() {
            return Err(format!(
                "terrain-spacing {spacing_m} is outside the camera range"
            ));
        }
        let mut sources: Vec<Source> = Vec::new();
        for spec in specs {
            let full = dir.join(&spec.path);
            let source = Source {
                data: Terrain::open(&full)?,
                spec: Arc::new(spec.clone()),
                inset: None,
            };
            if let Some(other) = sources.iter().find(|other| overlaps(&source, other)) {
                return Err(format!(
                    "overlapping terrain cells in {} and {}",
                    spec.path, other.spec.path
                ));
            }
            sources.push(source);
        }
        let cells = sources
            .iter()
            .map(|source| {
                let [x, z] = source.data.cells();
                u64::from(x) * u64::from(z)
            })
            .fold(0_u64, u64::saturating_add);
        let slots = usize::try_from(cells)
            .unwrap_or(WINDOW)
            .saturating_add(NEAR_SLOTS)
            .min(WINDOW);
        world.frame_budget_bytes = NEAR_BUDGET + (slots - NEAR_SLOTS) as u64 * DISTANT_CELL_BUDGET;
        let mut patches = BTreeSet::new();
        let mut extra = 0;
        for (parent, spec) in specs.iter().enumerate() {
            for path in &spec.insets {
                let data = Terrain::open(&dir.join(path))?;
                let inset = Inset::new(parent, &sources[parent], &data, spacing_m)
                    .map_err(|err| format!("terrain-inset {path}: {err}"))?;
                if !patches.insert((parent, inset.cell, inset.patch)) {
                    return Err(format!("overlapping terrain-inset {path}"));
                }
                let [nx, nz] = data.cells();
                extra += (nx * nz) as usize;
                sources.push(Source {
                    data,
                    spec: Arc::clone(&sources[parent].spec),
                    inset: Some(inset),
                });
            }
        }
        let near_slots = NEAR_SLOTS + extra;
        let slots = slots + extra;
        let fixed = world.objects.len();
        let mut obstacles = Obstacles::default();
        let mut damage = Damage::default();
        let mut children = children::Children::default();
        // Decode at most one model ahead. Keep collision IDs, draw order and
        // errors in scene order, even when the consumer stops on a bad model.
        std::thread::scope(|scope| {
            if models.is_empty() {
                return Ok(());
            }
            let (sender, ready) = mpsc::sync_channel(0);
            scope.spawn(move || {
                for path in models {
                    let model = load_model(dir, path);
                    let failed = model.is_err();
                    if sender.send((path, model)).is_err() || failed {
                        break;
                    }
                }
            });
            for (path, model) in ready {
                let (mut model, lease) = model?;
                let mut slots = if scenery_cells.is_none() {
                    children.attach(path, &mut model, &mut world.scene, defaults, &entry.overrides)?
                } else {
                    std::collections::HashMap::new()
                };
                obstacles
                    .add_model(&model)
                    .map_err(|err| format!("terrain model {path}: {err}"))?;
                imported_plants::extract(world, &mut model, &mut slots)?;
                let mapping = lease.with_dags(|| {
                    damage.add_model(world, &model, fixed, &obstacles, scenery_cells.is_some(), |instance, draw| {
                        if let Some(&slot) = slots.get(&instance) {
                            children.bind(slot, draw);
                        }
                    })
                });
                match genos_load::load_object_levels(&dir.join(path)) {
                    Ok(Some((levels, lease))) => {
                        lease.with_dags(|| world.add_object_levels(&model, &mapping, &levels));
                    }
                    Ok(None) => {}
                    Err(error) => eprintln!("genos: keeping original geometry for {path}: {error}"),
                }
            }
            Ok::<_, String>(())
        })?;
        let mut grades = entry
            .path
            .as_ref()
            .map(|p| genos_terrain::grade::Grades::load(&p.with_extension("grades.json")))
            .transpose()?
            .unwrap_or_default();
        grading::anchor(&mut grades, &world.scene)?;
        let grades = Arc::new(grades);
        let mut plants = Foliage::new(dir, &entry.name)?;
        let history = plants.layers.open(dir, foliage, models, *scenery_cells, &mut obstacles)?;
        obstacles.set_grades(grades.clone());
        obstacles.build();
        if let Some(cells) = scenery_cells {
            obstacles.stream_collision(eye, *cells);
        }
        damage.cache_fragments(world, fixed);
        let id = if let Some(detail) = detail {
            let path = &detail.path;
            let bytes = std::fs::read(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
            let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
            detail_surface(world, &image, detail.span_mm)
                .ok_or_else(|| format!("cannot add terrain detail {path}"))?
        } else {
            let id = world.surfaces.len();
            world.surfaces.push(genos_render::Surface {
                roughness: 1.0,
                ..Default::default()
            });
            id
        };
        world.surfaces[id].material_flags |= genos_render::MAT_TERRAIN;
        let surface = TerrainSurface {
            id,
            textured: detail.is_some(),
        };
        let scenery = world.objects[fixed..].iter().map(geometry_bytes).sum::<u64>();
        let mut stream = Self {
            ground: Ground {
                obstacles: Arc::new(obstacles),
                sources: Arc::new(sources),
                grades,
                spacing_m,
                tiles: Tiles::new(),
                survey: BTreeMap::new(),
            },
            foliage: plants,
            damage,
            children,
            scenery: scenery_cells.map(|cells| scenery::Residency::open(world, fixed, eye, cells)).transpose()?,
            shadows: scenery_cells.and_then(|cells| genos_render::ShadowStream::open(world, fixed, cells)),
            textures: scenery_cells.and_then(|cells| genos_render::TextureStream::open(world, fixed, cells)),
            base: world.objects.len(),
            models: world.objects.len() - fixed,
            surface,
            slots: vec![None; slots],
            frames: vec![genos_math::curvature::CellFrame::new([0., 0.]); slots],
            near_slots,
            eye,
            pending: None,
            detail: Vec::new(),
            next: Vec::new(),
            base_budget: world.frame_budget_bytes + scenery,
        };
        for (index, s) in stream.ground.sources.iter().enumerate() {
            s.request(index, eye, &[], &mut stream.detail);
        }
        let wanted = stream.wanted(eye);
        let initial = load(
            &stream.ground.sources,
            &stream.ground.grades,
            &stream.missing(&wanted),
            spacing_m,
            surface,
            Tiles::new(),
        )?;
        world
            .objects
            .resize_with(stream.base + slot_start(slots, near_slots), vacant);
        world.terrain_horizon_m = stream.view_m().min(MAX_HORIZON_M);
        stream.install(&wanted, initial, world)?;
        stream
            .foliage
            .load(foliage, eye, &mut stream.ground, world, history.as_ref())?;
        stream.blend(eye, world);
        Ok(Some(stream))
    }

    pub(super) fn sync_damage(&mut self, world: &mut World, dt: f32) {
        let scenery = &mut world.objects[self.base - self.models..self.base];
        if self.damage.sync(&self.ground.obstacles, scenery, dt) {
            self.damage.cache_fragments(world, self.base - self.models);
        }
    }

    /// A topology edit rebuilds the fixed scene, changing the starting
    /// index of the streamed draws. Move their storage without reloading.
    pub(super) fn move_to(&mut self, old: &mut World, new: &mut World) {
        for object in &mut new.objects {
            if matches!(object.kind, DrawKind::Fixed(genos_render::FixedPart::Floor)) {
                object.hidden = true;
                object.affects_light = false;
            }
        }
        new.frame_budget_bytes = old.frame_budget_bytes;
        new.terrain_horizon_m = old.terrain_horizon_m;
        new.vegetation_focal_px = old.vegetation_focal_px;
        let start = self.base;
        self.base = new.objects.len() + self.models;
        let end = start + slot_start(self.slots.len(), self.near_slots);
        new.move_landscape_from(old, start - self.models..end);
        self.damage.cache_fragments(new, self.base - self.models);
        self.foliage.rebind(new, &self.ground);
    }

    fn wanted(&self, [x, y, z]: [f32; 3]) -> Wanted {
        let [cx, cz] = cell_at([x, z], self.ground.spacing_m);
        let mut wanted = Wanted::new();
        for z in cz.saturating_sub(RADIUS)..=cz.saturating_add(RADIUS) {
            for x in cx.saturating_sub(RADIUS)..=cx.saturating_add(RADIUS) {
                let cell = [x, z];
                if let Some(source) = self
                    .ground
                    .sources
                    .iter()
                    .take_while(|s| s.inset.is_none())
                    .position(|s| s.spec.active_y.contains(&y) && s.data.contains(cell))
                {
                    wanted.insert(Key::regional(source, cell, [cx, cz]));
                }
            }
        }
        wanted.extend(self.detail.iter().copied());
        wanted
    }

    fn missing(&self, wanted: &Wanted) -> Vec<Key> {
        let held = self.slots.iter().flatten().copied().collect();
        wanted.difference(&held).copied().collect()
    }

    fn install(&mut self, wanted: &Wanted, batch: Batch, world: &mut World) -> Result<(), String> {
        let loaded = batch.draws.len();
        let mut evicted = 0;
        let mut near = Vec::new();
        let mut distant = Vec::new();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.is_some_and(|key| !wanted.contains(&key)) {
                let start = self.base + slot_start(i, self.near_slots);
                world.objects[start..self.base + slot_start(i + 1, self.near_slots)]
                    .fill_with(vacant);
                if let Some(old) = *slot {
                    self.ground.survey.remove(&(old.source, old.cell));
                }
                evicted += 1;
                *slot = None;
            }
            if slot.is_none() {
                if i < self.near_slots {
                    near.push(i);
                } else {
                    distant.push(i);
                }
            }
        }
        for (key, patches) in batch.draws {
            let free = if key.nearby(&self.ground.sources) {
                &mut near
            } else {
                &mut distant
            };
            let Some(i) = free.pop() else {
                unreachable!("each cell in the terrain window has a slot")
            };
            self.slots[i] = Some(key);
            let spacing = self.ground.sources[key.source].spacing(self.ground.spacing_m);
            let origin = genos_terrain::cell_origin_m(key.cell, spacing);
            self.frames[i] = genos_math::curvature::CellFrame::new(
                origin.map(|v| v + genos_terrain::cell_m(spacing) * 0.5),
            );
            let start = self.base + slot_start(i, self.near_slots);
            for (target, patch) in world.objects
                [start..self.base + slot_start(i + 1, self.near_slots)]
                .iter_mut()
                .zip(patches)
            {
                *target = patch;
            }
        }
        let mut changed: Vec<_> = batch.tiles.keys().copied().collect();
        self.ground.survey.extend(batch.survey);
        self.ground.tiles.extend(batch.tiles);
        self.ground.tiles.retain(|&(source, cell), _| {
            let keep = self.slots[..self.near_slots]
                .iter()
                .flatten()
                .any(|k| k.source == source && k.cell == cell);
            if !keep {
                changed.push((source, cell));
            }
            keep
        });
        if !changed.is_empty() {
            if let Some(level) = world.scene.water.sea_level() {
                world.scene.water.follow_coast(self.eye, true, |x, z| {
                    self.ground.terrain_height([x, genos_math::f32_from_f64(level), z])
                });
            }
            self.foliage.reproject(&self.ground, world, &changed)?;
        }
        // Switch the parent and all of its children in the same frame.
        let mut refined = 0;
        for (source, s) in self.ground.sources.iter().enumerate() {
            let Some(parent) = s.inset else { continue };
            let active = self.ground.tiles.contains_key(&(source, s.data.origin()));
            if let Some(i) = self.slots[..self.near_slots].iter().position(|slot| {
                slot.is_some_and(|k| k.source == parent.parent && k.cell == parent.cell)
            }) {
                world.objects[self.base + i * PATCHES + parent.patch].hidden = active;
                refined += usize::from(active);
            }
        }
        let mut lod = [0_u32; 4];
        for key in self
            .slots
            .iter()
            .flatten()
            .filter(|k| self.ground.sources[k.source].inset.is_some())
        {
            lod[key.step.trailing_zeros() as usize] += 1;
        }
        let mut inset = 0;
        let mut total = 0;
        for obj in world.objects
            [self.base..self.base + slot_start(self.slots.len(), self.near_slots)]
            .iter()
            .filter(|o| !o.hidden)
        {
            let bytes = geometry_bytes(obj);
            if matches!(&obj.kind, DrawKind::Terrain { patch, .. } if !patch.is_regional()) {
                inset += bytes;
            }
            total += bytes;
        }
        world.frame_budget_bytes = self.base_budget + inset;
        eprintln!(
            "terrain: loaded {loaded}, evicted {evicted}, resident {}, nearby {}, refined {refined}, view {:.0} m, inset cells at strides 1/2/4/8 {lod:?}, terrain bytes {}, inset bytes {}, budget {}",
            wanted.len(),
            self.ground.tiles.len(),
            self.view_m(), total, inset, world.frame_budget_bytes
        );
        Ok(())
    }

    fn blend(&self, eye: [f32; 3], world: &mut World) {
        for (i, slot) in self.slots[..self.near_slots].iter().enumerate() {
            let Some(k) = slot else { continue };
            let source = &self.ground.sources[k.source];
            let Some(inset) = source.inset else { continue };
            let weight = inset.lod.blend(eye, source.local(k.cell), k.step);
            let start = self.base + i * PATCHES;
            for obj in &mut world.objects[start..start + PATCHES] {
                if let DrawKind::Terrain { blend, .. } = &mut obj.kind {
                    *blend = weight;
                }
            }
        }
    }

    pub(super) fn update(&mut self, eye: [f32; 3], world: &mut World) -> Result<(), String> {
        self.ground.obstacles.prefetch_collision(eye);
        if let Some(shadows) = &mut self.shadows { shadows.update(eye); }
        if let Some(textures) = &mut self.textures { textures.update(world, eye); }
        if let Some(scenery) = &mut self.scenery {
            scenery.update(eye, &mut world.objects[self.base - self.models..self.base])?;
        }
        self.advance(eye, world)?;
        if let Some(level) = world.scene.water.sea_level() {
            world.scene.water.follow_coast(eye, false, |x, z| {
                self.ground.terrain_height([x, genos_math::f32_from_f64(level), z])
            });
        }
        self.foliage.follow(eye, &self.ground, world)?;
        self.blend(eye, world);
        Ok(())
    }

    pub(super) fn prepare(&mut self, eye: [f32; 3], world: &mut World) -> Result<(), String> {
        if let Some(scenery) = &mut self.scenery {
            scenery.prepare(eye, &mut world.objects[self.base - self.models..self.base])?;
        }
        loop {
            self.update(eye, world)?;
            let Some(job) = self.pending.take() else { return Ok(()) };
            let batch = job.rx.recv().map_err(|_| "terrain worker stopped")??;
            self.install(&job.wanted, batch, world)?;
        }
    }

    fn advance(&mut self, eye: [f32; 3], world: &mut World) -> Result<(), String> {
        self.next.clear();
        for (index, s) in self.ground.sources.iter().enumerate() {
            s.request(index, eye, &self.detail, &mut self.next);
        }
        let [x, y, z] = self.eye;
        let same_region = cell_at([x, z], self.ground.spacing_m)
            == cell_at([eye[0], eye[2]], self.ground.spacing_m)
            && self
                .ground
                .sources
                .iter()
                .take_while(|s| s.inset.is_none())
                .all(|s| s.spec.active_y.contains(&y) == s.spec.active_y.contains(&eye[1]));
        let same_window = same_region && self.detail == self.next;
        if let Some(job) = self.pending.take() {
            let result = match job.rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending = Some(job);
                    return Ok(());
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("terrain worker stopped".into())
                }
            };
            // During a fast approach the next stride may change before a
            // worker finishes. Publish the complete intermediate surface and
            // keep refining, but discard jobs for another floor or region.
            if same_region {
                self.install(&job.wanted, result?, world)?;
            }
        }
        if same_window {
            return Ok(());
        }
        std::mem::swap(&mut self.detail, &mut self.next);
        let wanted = self.wanted(eye);
        let missing = self.missing(&wanted);
        if !missing.is_empty() || self.slots.iter().flatten().count() != wanted.len() {
            if missing.is_empty() {
                self.install(&wanted, Batch::default(), world)?;
            } else {
                let sources = Arc::clone(&self.ground.sources);
                let grades = Arc::clone(&self.ground.grades);
                let retained = self.ground.tiles.clone();
                let surface = self.surface;
                let spacing_m = self.ground.spacing_m;
                let (tx, rx) = mpsc::channel();
                std::thread::Builder::new()
                    .name("terrain".into())
                    .spawn(move || {
                        let _ = tx.send(load(&sources, &grades, &missing, spacing_m, surface, retained));
                    })
                    .map_err(|e| format!("terrain worker: {e}"))?;
                self.pending = Some(Job { wanted, rx });
            }
        }
        self.eye = eye;
        Ok(())
    }
}

fn neighbours(tiles: &Tiles, source: usize, [x, z]: Cell) -> [Option<&Grid>; 4] {
    let neighbour = |dx, dz| {
        let cell = [x.checked_add(dx)?, z.checked_add(dz)?];
        tiles.get(&(source, cell)).map(AsRef::as_ref)
    };
    [
        neighbour(-1, 0),
        neighbour(1, 0),
        neighbour(0, -1),
        neighbour(0, 1),
    ]
}

fn load(
    sources: &[Source],
    grades: &genos_terrain::grade::Grades,
    missing: &[Key],
    spacing_m: f32,
    surface: TerrainSurface,
    mut retained: Tiles,
) -> Result<Batch, String> {
    let mut batch = Batch::default();
    for &Key { source, cell, .. } in missing.iter().filter(|k| k.nearby(sources)) {
        if !retained.contains_key(&(source, cell)) {
            let tile = Grid::load(&sources[source], cell, &retained, spacing_m, grades)
                .map_err(|e| format!("cell {cell:?}: {e}"))?;
            let grid = Arc::new(tile);
            batch.tiles.insert((source, cell), Arc::clone(&grid));
            retained.insert((source, cell), grid);
        }
    }
    for &key in missing {
        let spacing_m = sources[key.source].spacing(spacing_m);
        let [ox, oz] = key.cell.map(|v| v as f32 * f32::from(CELL_M));
        let origin = [ox, sources[key.source].spec.offset_y, oz];
        let distant;
        let tile = if key.nearby(sources) {
            retained[&(key.source, key.cell)].as_ref()
        } else {
            distant = Grid::load(&sources[key.source], key.cell, &retained, spacing_m, &Default::default())?;
            batch.survey.insert((key.source, key.cell), survey::Survey::sample(&distant, key.step));
            &distant
        };
        let sides = neighbours(&retained, key.source, key.cell);
        if let Some(inset) = sources[key.source].inset {
            let parent_sides = neighbours(&retained, inset.parent, inset.cell);
            let draws = refinement::build(
                tile,
                sides,
                parent_sides,
                origin,
                spacing_m,
                surface.id,
                key.step,
            );
            batch.draws.push((key, draws));
            continue;
        }
        let side = if key.nearby(sources) { SIDE } else { 1 };
        let mut patches = Vec::with_capacity(usize::from(side * side));
        for z in 0..side {
            for x in 0..side {
                patches.push(mesh(
                    tile,
                    sides,
                    origin,
                    [x * PATCH, z * PATCH],
                    spacing_m,
                    surface,
                    key,
                )?);
            }
        }
        batch.draws.push((key, patches));
    }
    Ok(batch)
}

fn linear(byte: u8) -> f32 {
    let v = f32::from(byte) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

// Take the central difference across a shared edge. At the very edge
// of the loaded data fall back to a one-sided derivative.
fn normal(
    tile: &Grid,
    [west, east, north, south]: [Option<&Grid>; 4],
    x: u16,
    z: u16,
    spacing_m: f32,
) -> [f32; 3] {
    let dx = gradient(x, |i| tile.height(i, z), west, east, |t, i| t.height(i, z));
    let dz = gradient(
        z,
        |i| tile.height(x, i),
        north,
        south,
        |t, i| t.height(x, i),
    );
    super::unit([-dx / spacing_m, 1.0, -dz / spacing_m])
}

fn gradient(
    at: u16,
    local: impl Fn(u16) -> f32,
    before: Option<&Grid>,
    after: Option<&Grid>,
    adjacent: impl Fn(&Grid, u16) -> f32,
) -> f32 {
    match at {
        0 => before.map_or_else(
            || local(1) - local(0),
            |t| (local(1) - adjacent(t, CELL_M - 1)) * 0.5,
        ),
        CELL_M => after.map_or_else(
            || local(CELL_M) - local(CELL_M - 1),
            |t| (adjacent(t, 1) - local(CELL_M - 1)) * 0.5,
        ),
        _ => (local(at + 1) - local(at - 1)) * 0.5,
    }
}

// Split each cell into smaller draws for frustum culling.
fn mesh(
    tile: &Grid,
    sides: [Option<&Grid>; 4],
    [ox, oy, oz]: [f32; 3],
    [sx, sz]: [u16; 2],
    spacing_m: f32,
    surface: TerrainSurface,
    key: Key,
) -> Result<Object, String> {
    let width = if key.step <= 4 { PATCH } else { CELL_M };
    let row = usize::from(width + 1);
    let world_x = |x| (ox + f32::from(x)) * spacing_m;
    let world_z = |z| (oz + f32::from(z)) * spacing_m;
    let mut samples = vec![None; row * row];
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    let count = 6 * usize::from(width / key.step).pow(2) + 12 * usize::from(width);
    let mut vertices = Vec::new();
    let mut indices = Vec::with_capacity(count);
    triangles(row, usize::from(key.step), key.rim.map(usize::from), |triangle| {
        if key.step == 1 && !tile.grading.is_empty() {
            let [x, z] = [triangle.map(|i| i % row), triangle.map(|i| i / row)]
                .map(|a| u16::try_from(a[0].min(a[1]).min(a[2])).unwrap_or_default());
            if tile.grading.covers(sx + x, sz + z) {
                return;
            }
        }
        for index in triangle {
            let id = *samples[index].get_or_insert_with(|| {
                let x = sx + u16::try_from(index % row).unwrap_or(0);
                let z = sz + u16::try_from(index / row).unwrap_or(0);
                let y = oy + tile.height(x, z);
                low = low.min(y);
                high = high.max(y);
                let rgb = tile.tile.albedo(x, z).map_or([0.4; 3], |v| v.map(linear));
                let uv = if surface.textured {
                    [f32::from(x) / 4.0, f32::from(z) / 4.0]
                } else {
                    [-1.0; 2]
                };
                let id = u32::try_from(vertices.len()).unwrap_or(u32::MAX);
                vertices.push(TerrainVertex::regional(
                    [world_x(x), y, world_z(z)],
                    normal(tile, sides, x, z, spacing_m),
                    rgb,
                    uv,
                ));
                id
            });
            indices.push(id);
        }
    });
    if key.step == 1 {
        tile.grading.append(
            [sx, sz],
            width,
            [ox, oy, oz],
            spacing_m,
            surface.textured,
            &mut vertices,
            &mut indices,
            &mut low,
            &mut high,
        );
    }
    let patch = TerrainPatch::regional(vertices, &indices)
        .ok_or_else(|| format!("invalid terrain indices at {:?}", key.cell))?;
    let r = f32::from(width) * spacing_m * 0.5;
    Ok(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [world_x(sx) + r, f32::midpoint(low, high), world_z(sz) + r],
            half: [r, (high - low) * 0.5, r],
        },
        kind: DrawKind::Terrain {
            patch,
            surface: surface.id,
            blend: 0.0,
        },
    })
}
