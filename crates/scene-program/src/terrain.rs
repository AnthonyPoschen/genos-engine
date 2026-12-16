//! Camera residency for height fields. Keep the object indices of placed
//! meshes stable when a row of terrain leaves the view.
use genos_render::{identity_pose, Bounds, DrawKind, Object, World};
use genos_scene_lib::TerrainSource;
use genos_terrain::{Terrain, Tile, CELL_M};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{mpsc, Arc};

type Cell = [i32; 2];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    source: usize,
    cell: Cell,
    coarse: bool,
}
struct Source {
    data: Terrain,
    spec: TerrainSource,
}
type Tiles = BTreeMap<(usize, Cell), Arc<Tile>>;
#[derive(Default)]
struct Batch {
    tiles: Tiles,
    draws: Vec<(Key, Vec<Object>)>,
}
const PATCH: u16 = 64;
const SIDE: u16 = CELL_M / PATCH;
const PATCHES: usize = (SIDE * SIDE) as usize;
const RADIUS: i32 = 2;
const WINDOW: usize = (2 * RADIUS + 1).pow(2) as usize;
// Leave a margin in the outer ring for a worker finishing a load.
const VIEW_SAMPLES: f32 = 448.0;
type Wanted = [Option<Key>; WINDOW];

struct Job {
    wanted: Wanted,
    rx: mpsc::Receiver<Result<Batch, String>>,
}

pub(super) struct Stream {
    sources: Arc<Vec<Source>>,
    spacing_m: f32,
    base: usize,
    models: usize,
    surface: Option<usize>,
    slots: Wanted,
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
            return Err(format!("terrain-spacing {spacing_m} is outside the camera range"));
        }
        let mut sources: Vec<Source> = Vec::new();
        for spec in specs {
            let full = dir.join(&spec.path);
            let source = Source {
                data: Terrain::open(&full)?,
                spec: spec.clone(),
            };
            if let Some(other) = sources.iter().find(|other| overlaps(&source, other)) {
                return Err(format!(
                    "overlapping terrain cells in {} and {}",
                    spec.path, other.spec.path
                ));
            }
            sources.push(source);
        }
        // Nine full-resolution cells and sixteen coarse cells can present over four
        // million expanded vertices. The room budget can drop whole patches.
        world.frame_budget_bytes = 384 * 1024 * 1024;
        let fixed = world.objects.len();
        for path in models {
            let model = genos_load::load_gltf_file(dir.join(path))
                .map_err(|e| format!("terrain model {path}: {e}"))?;
            world.add_landscape(&model);
        }
        let surface = if let Some(path) = detail {
            let bytes = std::fs::read(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
            let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
            let id = world
                .add_color_surface(image.width, image.height, image.pixels)
                .ok_or_else(|| format!("cannot add terrain detail {path}"))?;
            world.surfaces[id].material_flags |= genos_render::MAT_TERRAIN;
            Some(id)
        } else {
            None
        };
        let mut stream = Self {
            sources: Arc::new(sources),
            spacing_m,
            base: world.objects.len(),
            models: world.objects.len() - fixed,
            surface,
            slots: [None; WINDOW],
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
            .resize_with(stream.base + WINDOW * PATCHES, vacant);
        stream.install(&wanted, initial, world);
        Ok(stream)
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
        let start = self.base;
        self.base = new.objects.len() + self.models;
        new.objects.extend(
            old.objects
                .drain(start - self.models..start + WINDOW * PATCHES),
        );
        std::mem::swap(&mut old.surfaces, &mut new.surfaces);
        std::mem::swap(&mut old.color_atlas, &mut new.color_atlas);
        std::mem::swap(&mut old.normal_atlas, &mut new.normal_atlas);
    }

    fn wanted(&self, [x, y, z]: [f32; 3]) -> Wanted {
        let [cx, cz] = cell_at([x, z], self.spacing_m);
        let mut wanted = [None; WINDOW];
        let mut i = 0;
        for z in cz.saturating_sub(RADIUS)..=cz.saturating_add(RADIUS) {
            for x in cx.saturating_sub(RADIUS)..=cx.saturating_add(RADIUS) {
                let cell = [x, z];
                if let Some(source) = self
                    .sources
                    .iter()
                    .position(|s| s.spec.active_y.contains(&y) && s.data.contains(cell))
                {
                    wanted[i] = Some(Key {
                        source,
                        cell,
                        coarse: x.abs_diff(cx).max(z.abs_diff(cz)) > 1,
                    });
                    i += 1;
                }
            }
        }
        wanted
    }

    fn missing(&self, wanted: &Wanted) -> Vec<Key> {
        wanted
            .iter()
            .flatten()
            .copied()
            .filter(|&key| !self.slots.contains(&Some(key)))
            .collect()
    }

    fn install(&mut self, wanted: &Wanted, batch: Batch, world: &mut World) {
        let count = batch.tiles.len();
        self.tiles.retain(|&(source, cell), _| {
            wanted
                .iter()
                .flatten()
                .any(|k| (k.source, k.cell) == (source, cell))
        });
        self.tiles.extend(batch.tiles);
        let mut evicted = 0;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.is_some() && !wanted.contains(slot) {
                let start = self.base + i * PATCHES;
                world.objects[start..start + PATCHES].fill_with(vacant);
                if slot.is_some_and(|k| !self.tiles.contains_key(&(k.source, k.cell))) {
                    evicted += 1;
                }
                *slot = None;
            }
        }
        let empty = self
            .slots
            .iter_mut()
            .enumerate()
            .filter(|(_, slot)| slot.is_none());
        for ((i, slot), (cell, patches)) in empty.zip(batch.draws) {
            *slot = Some(cell);
            let start = self.base + i * PATCHES;
            for (target, patch) in world.objects[start..start + PATCHES]
                .iter_mut()
                .zip(patches)
            {
                *target = patch;
            }
        }
        eprintln!(
            "terrain: loaded {count}, evicted {evicted}, resident {}",
            self.slots.iter().flatten().count()
        );
    }

    /// At most one request in flight. A teleport supersedes its result.
    pub(super) fn update(&mut self, eye: [f32; 3], world: &mut World) -> Result<(), String> {
        let wanted = self.wanted(eye);
        if let Some(job) = &self.pending {
            let result = match job.rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("terrain worker stopped".into())
                }
            };
            if job.wanted == wanted {
                self.install(&wanted, result?, world);
            }
            self.pending = None;
        }
        let missing = self.missing(&wanted);
        if !missing.is_empty()
            || self.slots.iter().flatten().count() != wanted.iter().flatten().count()
        {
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
        Ok(())
    }
}

fn load(
    sources: &[Source],
    missing: &[Key],
    spacing_m: f32,
    surface: Option<usize>,
    mut retained: Tiles,
) -> Result<Batch, String> {
    let mut batch = Batch::default();
    for &Key { source, cell, .. } in missing {
        if let std::collections::btree_map::Entry::Vacant(entry) = retained.entry((source, cell)) {
            let tile = sources[source]
                .data
                .load_cell(cell)
                .map_err(|e| format!("cell {cell:?}: {e}"))?;
            batch
                .tiles
                .insert((source, cell), Arc::clone(entry.insert(Arc::new(tile))));
        }
    }
    for &key in missing {
        let [ox, oz] = key.cell.map(|v| v as f32 * f32::from(CELL_M));
        let origin = [ox, sources[key.source].spec.offset_y, oz];
        let tile = &retained[&(key.source, key.cell)];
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
        let mut patches = Vec::with_capacity(PATCHES);
        for z in 0..SIDE {
            for x in 0..SIDE {
                patches.push(mesh(
                    tile,
                    sides,
                    origin,
                    [x * PATCH, z * PATCH],
                    spacing_m,
                    surface,
                    key.coarse,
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
    tile: &Tile,
    [west, east, north, south]: [Option<&Tile>; 4],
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
    before: Option<&Tile>,
    after: Option<&Tile>,
    adjacent: impl Fn(&Tile, u16) -> f32,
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
    tile: &Tile,
    sides: [Option<&Tile>; 4],
    [ox, oy, oz]: [f32; 3],
    [sx, sz]: [u16; 2],
    spacing_m: f32,
    surface: Option<usize>,
    coarse: bool,
) -> Object {
    let row = usize::from(PATCH + 1);
    let world_x = |x| (ox + f32::from(x)) * spacing_m;
    let world_z = |z| (oz + f32::from(z)) * spacing_m;
    let mut samples = Vec::with_capacity(row * row);
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    for z in sz..=sz + PATCH {
        for x in sx..=sx + PATCH {
            let y = oy + tile.height(x, z);
            low = low.min(y);
            high = high.max(y);
            let rgb = tile.albedo(x, z).map_or([0.4; 3], |v| v.map(linear));
            let uv = [f32::from(x) / 4.0, f32::from(z) / 4.0];
            samples.push((
                [world_x(x), y, world_z(z)],
                normal(tile, sides, x, z, spacing_m),
                rgb,
                uv,
            ));
        }
    }
    let count = usize::from(PATCH).pow(2) * if coarse { 1 } else { 6 };
    let mut vertices = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    let mut texcoords = Vec::with_capacity(if surface.is_some() { count } else { 0 });
    triangles(row, coarse, |triangle| {
        for index in triangle {
            let (position, n, color, uv) = samples[index];
            vertices.push(position);
            normals.push(n);
            colors.push(color);
            if surface.is_some() {
                texcoords.push(uv);
            }
        }
    });
    let r = f32::from(PATCH) * spacing_m * 0.5;
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [
                world_x(sx) + r,
                f32::midpoint(low, high),
                world_z(sz) + r,
            ],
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
            surface,
        },
    }
}

// A coarse patch retains every sample along its perimeter. Fan the outer
// quads to those samples so adjoining patches may change levels separately.
fn triangles(row: usize, coarse: bool, mut emit: impl FnMut([usize; 3])) {
    let end = row - 1;
    let step = if coarse { 4 } else { 1 };
    for z in (0..end).step_by(step) {
        for x in (0..end).step_by(step) {
            let a = z * row + x;
            let b = a + step * row;
            let c = b + step;
            let d = a + step;
            let outer = [x == 0, z + step == end, x + step == end, z == 0];
            if !coarse || !outer.contains(&true) {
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
fn both_levels_cover_the_patch_with_the_same_border_samples() {
    let row = usize::from(PATCH) + 1;
    for coarse in [false, true] {
        let mut area = 0;
        let mut edges = std::collections::BTreeMap::new();
        triangles(row, coarse, |[a, b, c]| {
            let [p, q, r] =
                [a, b, c].map(|i| [i % row, i / row].map(|n| i32::try_from(n).unwrap_or(i32::MAX)));
            let twice = (q[1] - p[1]) * (r[0] - p[0]) - (q[0] - p[0]) * (r[1] - p[1]);
            assert!(twice > 0);
            area += twice;
            for (i, j) in [(a, b), (b, c), (c, a)] {
                *edges.entry([i.min(j), i.max(j)]).or_insert(0) += 1;
            }
        });
        assert_eq!(area, 2 * i32::from(PATCH).pow(2));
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
