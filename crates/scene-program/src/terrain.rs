//! Camera residency for height fields. Keep the object indices of placed
//! meshes stable when a row of terrain leaves the view.
mod damage;
mod inset;
use damage::Damage;
use genos_render::{identity_pose, Bounds, DrawKind, Object, World};
use genos_scene_lib::TerrainSource;
use genos_terrain::collision::Obstacles;
use genos_terrain::{Terrain, CELL_M};
use inset::{Grid, Inset};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{mpsc, Arc};

type Cell = [i32; 2];
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    cell: Cell,
    step: u16,
}
impl Key {
    fn nearby(self) -> bool {
        self.step <= 4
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

pub(super) struct Stream {
    pub(super) obstacles: Arc<Obstacles>,
    damage: Damage,
    sources: Arc<Vec<Source>>,
    spacing_m: f32,
    base: usize,
    models: usize,
    surface: TerrainSurface,
    slots: Vec<Option<Key>>,
    near_slots: usize,
    eye: [f32; 3],
    tiles: Tiles,
    pending: Option<Job>,
}

fn cell_at(eye: [f32; 2], spacing_m: f32) -> Cell {
    // Floor before the saturating cast so a point just west of 0 is in -1.
    eye.map(|m| (m / (f32::from(CELL_M) * spacing_m)).floor() as i32)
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

fn vacant() -> Object {
    Object {
        hidden: true,
        affects_light: false,
        bounds: Bounds {
            center: [0.0; 3],
            half: [0.0; 3],
        },
        kind: DrawKind::Mesh {
            vertices: Vec::new(),
            normals: Vec::new(),
            texcoords: Vec::new(),
            colors: Vec::new(),
            color: [1.0; 3],
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
        },
    }
}

impl Stream {
    pub(super) fn view_m(&self) -> f32 {
        VIEW_SAMPLES * self.spacing_m
    }

    pub(super) fn open(
        dir: &Path,
        specs: &[TerrainSource],
        spacing_m: f32,
        detail: Option<&str>,
        models: &[String],
        eye: [f32; 3],
        world: &mut World,
    ) -> Result<Self, String> {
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
                let inset = Inset::new(parent, &sources[parent].data, &data)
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
        // A full fine cell has 256² × 6 vertices, plus headroom for scenery.
        world.frame_budget_bytes += extra as u64 * 32 * 1024 * 1024;
        let fixed = world.objects.len();
        let mut obstacles = Obstacles::default();
        let mut damage = Damage::default();
        for path in models {
            let model = genos_load::load_gltf_file(dir.join(path))
                .map_err(|e| format!("terrain model {path}: {e}"))?;
            obstacles.add_model(&model).map_err(|err| format!("terrain model {path}: {err}"))?;
            damage.add_model(world, &model, fixed);
        }
        obstacles.build();
        let id = if let Some(path) = detail {
            let bytes = std::fs::read(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
            let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
            world
                .add_color_surface(image.width, image.height, image.pixels)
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
        let mut stream = Self {
            obstacles: Arc::new(obstacles),
            damage,
            sources: Arc::new(sources),
            spacing_m,
            base: world.objects.len(),
            models: world.objects.len() - fixed,
            surface,
            slots: vec![None; slots],
            near_slots,
            eye,
            tiles: Tiles::new(),
            pending: None,
        };
        let wanted = stream.wanted(eye);
        let initial = load(
            &stream.sources,
            &stream.missing(&wanted),
            spacing_m,
            surface,
            Tiles::new(),
        )?;
        world
            .objects
            .resize_with(stream.base + slot_start(slots, near_slots), vacant);
        world.terrain_horizon_m = stream.view_m().min(MAX_HORIZON_M);
        stream.install(&wanted, initial, world);
        Ok(stream)
    }

    pub(super) fn sync_damage(&mut self, world: &mut World, dt: f32) {
        let scenery = &mut world.objects[self.base - self.models..self.base];
        self.damage.sync(&self.obstacles, scenery, dt);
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
        let start = self.base;
        self.base = new.objects.len() + self.models;
        new.objects.extend(
            old.objects
                .drain(start - self.models..start + slot_start(self.slots.len(), self.near_slots)),
        );
        std::mem::swap(&mut old.surfaces, &mut new.surfaces);
        std::mem::swap(&mut old.color_atlas, &mut new.color_atlas);
        std::mem::swap(&mut old.normal_atlas, &mut new.normal_atlas);
    }

    fn wanted(&self, [x, y, z]: [f32; 3]) -> Wanted {
        let [cx, cz] = cell_at([x, z], self.spacing_m);
        let mut wanted = Wanted::new();
        for z in cz.saturating_sub(RADIUS)..=cz.saturating_add(RADIUS) {
            for x in cx.saturating_sub(RADIUS)..=cx.saturating_add(RADIUS) {
                let cell = [x, z];
                if let Some(source) = self
                    .sources
                    .iter()
                    .take_while(|s| s.inset.is_none())
                    .position(|s| s.spec.active_y.contains(&y) && s.data.contains(cell))
                {
                    let step = match x.abs_diff(cx).max(z.abs_diff(cz)) {
                        0 | 1 => 1,
                        NEAR_RADIUS => 4,
                        3..=5 => 8,
                        _ => 16,
                    };
                    wanted.insert(Key { source, cell, step });
                }
            }
        }
        for (source, s) in self.sources.iter().enumerate() {
            if s.inset.is_some() && s.active([x, y, z], self.spacing_m) {
                s.request(source, &mut wanted);
            }
        }
        wanted
    }

    fn missing(&self, wanted: &Wanted) -> Vec<Key> {
        let held = self.slots.iter().flatten().copied().collect();
        wanted.difference(&held).copied().collect()
    }

    fn install(&mut self, wanted: &Wanted, batch: Batch, world: &mut World) {
        let loaded = batch.draws.len();
        let mut evicted = 0;
        let mut near = Vec::new();
        let mut distant = Vec::new();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.is_some_and(|key| !wanted.contains(&key)) {
                let start = self.base + slot_start(i, self.near_slots);
                world.objects[start..self.base + slot_start(i + 1, self.near_slots)]
                    .fill_with(vacant);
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
            let free = if key.nearby() {
                &mut near
            } else {
                &mut distant
            };
            let Some(i) = free.pop() else {
                unreachable!("each cell in the terrain window has a slot")
            };
            self.slots[i] = Some(key);
            let start = self.base + slot_start(i, self.near_slots);
            for (target, patch) in world.objects
                [start..self.base + slot_start(i + 1, self.near_slots)]
                .iter_mut()
                .zip(patches)
            {
                *target = patch;
            }
        }
        self.tiles.extend(batch.tiles);
        self.tiles.retain(|&(source, cell), _| {
            self.slots[..self.near_slots]
                .iter()
                .flatten()
                .any(|k| k.source == source && k.cell == cell)
        });
        // Switch the parent and all of its children in the same frame.
        let mut refined = 0;
        for (source, s) in self.sources.iter().enumerate() {
            let Some(parent) = s.inset else { continue };
            let active = self.tiles.contains_key(&(source, s.data.origin()));
            if let Some(i) = self.slots[..self.near_slots].iter().position(|slot| {
                slot.is_some_and(|k| k.source == parent.parent && k.cell == parent.cell)
            }) {
                world.objects[self.base + i * PATCHES + parent.patch].hidden = active;
                refined += usize::from(active);
            }
        }
        eprintln!(
            "terrain: loaded {loaded}, evicted {evicted}, resident {}, nearby {}, refined {refined}, view {:.0} m",
            wanted.len(),
            self.tiles.len(),
            self.view_m()
        );
    }

    /// At most one request in flight. A teleport supersedes its result.
    pub(super) fn update(&mut self, eye: [f32; 3], world: &mut World) -> Result<(), String> {
        let [x, _, z] = self.eye;
        let same_window = cell_at([x, z], self.spacing_m)
            == cell_at([eye[0], eye[2]], self.spacing_m)
            && self
                .sources
                .iter()
                .all(|s| s.active(self.eye, self.spacing_m) == s.active(eye, self.spacing_m));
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
            if same_window {
                self.install(&job.wanted, result?, world);
            }
        }
        if same_window {
            return Ok(());
        }
        let wanted = self.wanted(eye);
        let missing = self.missing(&wanted);
        if !missing.is_empty() || self.slots.iter().flatten().count() != wanted.len() {
            if missing.is_empty() {
                self.install(&wanted, Batch::default(), world);
            } else {
                let sources = Arc::clone(&self.sources);
                let retained = self.tiles.clone();
                let surface = self.surface;
                let spacing_m = self.spacing_m;
                let (tx, rx) = mpsc::channel();
                std::thread::Builder::new()
                    .name("terrain".into())
                    .spawn(move || {
                        let _ = tx.send(load(&sources, &missing, spacing_m, surface, retained));
                    })
                    .map_err(|e| format!("terrain worker: {e}"))?;
                self.pending = Some(Job { wanted, rx });
            }
        }
        self.eye = eye;
        Ok(())
    }
}

fn load(
    sources: &[Source],
    missing: &[Key],
    spacing_m: f32,
    surface: TerrainSurface,
    mut retained: Tiles,
) -> Result<Batch, String> {
    let mut batch = Batch::default();
    for &Key { source, cell, .. } in missing.iter().filter(|k| k.nearby()) {
        if !retained.contains_key(&(source, cell)) {
            let tile = Grid::load(&sources[source], cell, &retained)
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
        let tile = if key.nearby() {
            retained[&(key.source, key.cell)].as_ref()
        } else {
            distant = Grid::load(&sources[key.source], key.cell, &retained)?;
            &distant
        };
        let [cx, cz] = key.cell;
        let neighbour = |dx, dz| {
            let cell = [cx.checked_add(dx)?, cz.checked_add(dz)?];
            retained.get(&(key.source, cell)).map(AsRef::as_ref)
        };
        let sides = [
            neighbour(-1, 0),
            neighbour(1, 0),
            neighbour(0, -1),
            neighbour(0, 1),
        ];
        let side = if key.nearby() { SIDE } else { 1 };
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
                ));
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
) -> Object {
    let width = if key.nearby() { PATCH } else { CELL_M };
    let row = usize::from(width + 1);
    let world_x = |x| (ox + f32::from(x)) * spacing_m;
    let world_z = |z| (oz + f32::from(z)) * spacing_m;
    let mut samples = vec![None; row * row];
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    let count = 6 * usize::from(width / key.step).pow(2) + 12 * usize::from(width);
    let mut vertices = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    let mut texcoords = Vec::with_capacity(if surface.textured { count } else { 0 });
    triangles(row, usize::from(key.step), |triangle| {
        for index in triangle {
            let (position, n, color, uv) = *samples[index].get_or_insert_with(|| {
                let x = sx + u16::try_from(index % row).unwrap_or(0);
                let z = sz + u16::try_from(index / row).unwrap_or(0);
                let y = oy + tile.height(x, z);
                low = low.min(y);
                high = high.max(y);
                let rgb = tile.tile.albedo(x, z).map_or([0.4; 3], |v| v.map(linear));
                let uv = [f32::from(x) / 4.0, f32::from(z) / 4.0];
                (
                    [world_x(x), y, world_z(z)],
                    normal(tile, sides, x, z, spacing_m),
                    rgb,
                    uv,
                )
            });
            vertices.push(position);
            normals.push(n);
            colors.push(color);
            if surface.textured {
                texcoords.push(uv);
            }
        }
    });
    let r = f32::from(width) * spacing_m * 0.5;
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [world_x(sx) + r, f32::midpoint(low, high), world_z(sz) + r],
            half: [r, (high - low) * 0.5, r],
        },
        kind: DrawKind::Mesh {
            vertices,
            normals,
            texcoords,
            color: [1.0; 3],
            colors,
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: Some(surface.id),
        },
    }
}

// A coarse patch retains every sample along its perimeter. Fan the outer
// quads to those samples so adjoining patches may change levels separately.
fn triangles(row: usize, step: usize, mut emit: impl FnMut([usize; 3])) {
    let end = row - 1;
    for z in (0..end).step_by(step) {
        for x in (0..end).step_by(step) {
            let a = z * row + x;
            let b = a + step * row;
            let c = b + step;
            let d = a + step;
            let outer = [x == 0, z + step == end, x + step == end, z == 0];
            if step == 1 || !outer.contains(&true) {
                emit([a, b, d]);
                emit([d, b, c]);
                continue;
            }
            let mid = a + (step / 2) * (row + 1);
            for ((from, to), split) in [(a, b), (b, c), (c, d), (d, a)].into_iter().zip(outer) {
                if split {
                    let at = |i| (from * (step - i) + to * i) / step;
                    for i in 0..step {
                        emit([mid, at(i), at(i + 1)]);
                    }
                } else {
                    emit([mid, from, to]);
                }
            }
        }
    }
}

#[test]
fn all_levels_cover_the_patch_with_the_same_border_samples() {
    for (width, step) in [(PATCH, 1), (PATCH, 4), (CELL_M, 8), (CELL_M, 16)] {
        let row = usize::from(width) + 1;
        let mut area = 0;
        let mut edges = std::collections::BTreeMap::new();
        triangles(row, step, |[a, b, c]| {
            let [p, q, r] =
                [a, b, c].map(|i| [i % row, i / row].map(|n| i32::try_from(n).unwrap_or(i32::MAX)));
            let twice = (q[1] - p[1]) * (r[0] - p[0]) - (q[0] - p[0]) * (r[1] - p[1]);
            assert!(twice > 0);
            area += twice;
            for (i, j) in [(a, b), (b, c), (c, a)] {
                *edges.entry([i.min(j), i.max(j)]).or_insert(0) += 1;
            }
        });
        assert_eq!(area, 2 * i32::from(width).pow(2));
        for ([i, j], n) in edges {
            let border = (i % row == j % row && [0, row - 1].contains(&(i % row)))
                || (i / row == j / row && [0, row - 1].contains(&(i / row)));
            if border {
                assert!(j - i == 1 || j - i == row);
                assert_eq!(n, 1);
            } else {
                assert_eq!(n, 2);
            }
        }
    }
}
