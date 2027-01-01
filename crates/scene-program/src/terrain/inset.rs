//! A fine grid replaces exactly one 64-interval patch. Its cells and the
//! visibility of the parent patch change together in a single stream batch.
use super::{cell_at, Cell, Ground, Key, Source, Tiles, CELL_M, PATCH, SIDE};
use genos_math::Vec3;
use genos_terrain::{InsetLod, Terrain, Tile};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Inset {
    pub parent: usize,
    pub cell: Cell,
    pub patch: usize,
    pub lod: InsetLod,
}

impl Inset {
    pub fn new(parent: usize, base: &Source, data: &Terrain, spacing: f32) -> Result<Self, String> {
        let lod = InsetLod::new(data, spacing, base.spec.offset_y)?;
        let divisions = i32::from(lod.divisions());
        let origin = data.origin();
        let side = i32::from(SIDE);
        let coords = origin.map(|v| v / divisions);
        let cell = coords.map(|v| v.div_euclid(side));
        if !base.data.contains(cell) {
            return Err("inset is outside its parent terrain".into());
        }
        let [x, z] = coords.map(|v| v.rem_euclid(side));
        Ok(Self {
            parent,
            cell,
            patch: usize::try_from(z * side + x).map_err(|_| "invalid parent patch index")?,
            lod,
        })
    }

    fn factor(self) -> u16 {
        self.lod.divisions() * SIDE
    }
}

impl Source {
    pub fn spacing(&self, metres: f32) -> f32 {
        self.inset
            .map_or(metres, |i| metres / f32::from(i.factor()))
    }

    pub fn local(&self, cell: Cell) -> [u16; 2] {
        let origin = self.data.origin();
        [0, 1].map(|a| u16::try_from(cell[a] - origin[a]).unwrap_or_default())
    }

    pub fn request(&self, source: usize, eye: [f32; 3], held: &[Key], next: &mut Vec<Key>) {
        let Some(inset) = self.inset else { return };
        if !self.spec.active_y.contains(&eye[1]) {
            return;
        }
        let first = held.partition_point(|k| k.source < source);
        let resident = held.get(first).is_some_and(|k| k.source == source);
        if !inset.lod.visible(eye, resident) {
            return;
        }
        let [x, z] = self.data.origin();
        let n = inset.lod.divisions();
        for col in 0..n {
            for row in 0..n {
                let old = if resident {
                    held[first + usize::from(col * n + row)].step
                } else {
                    0
                };
                next.push(Key {
                    source,
                    cell: [x + i32::from(col), z + i32::from(row)],
                    rim: [1; 4],
                    step: inset.lod.step(eye, [col, row], old),
                });
            }
        }
    }
}

pub(super) struct Border {
    pub parent: Arc<Grid>,
    start: [u16; 2],
    pub factor: u16,
    width: u16,
    offset: [u16; 2],
}

pub(super) struct Grid {
    pub grading: super::grading::Grading,
    pub tile: Tile,
    pub border: Option<Border>,
}

impl Border {
    pub fn edge_distance(&self, x: u16, z: u16) -> u16 {
        let u = self.start[0] + x;
        let v = self.start[1] + z;
        u.min(v).min(self.width - u).min(self.width - v)
    }

    // Fine-cell origins and parent grid lines coincide at every supported scale.
    pub fn parent_node(&self, x: u16, z: u16) -> [u16; 2] {
        let local = [x, z];
        [0, 1].map(|i| self.offset[i] + (self.start[i] + local[i]) / self.factor)
    }

    pub fn parent_point(&self, x: u16, z: u16) -> [f32; 2] {
        let local = [x, z];
        [0, 1].map(|i| {
            f32::from(self.offset[i]) + f32::from(self.start[i] + local[i]) / f32::from(self.factor)
        })
    }
}

impl Grid {
    pub fn load(
        source: &Source,
        cell: Cell,
        loaded: &Tiles,
        spacing: f32,
        grades: &genos_terrain::grade::Grades,
    ) -> Result<Self, String> {
        let tile = source.data.load_cell(cell)?;
        let border = if let Some(i) = source.inset {
            let parent = loaded
                .get(&(i.parent, i.cell))
                .ok_or("missing inset parent")?;
            let index = u16::try_from(i.patch).map_err(|_| "invalid patch index")?;
            let offset = [index % SIDE, index / SIDE];
            Some(Border {
                parent: Arc::clone(parent),
                start: source.local(cell).map(|v| v * CELL_M),
                factor: i.factor(),
                width: i.lod.divisions() * CELL_M,
                offset: offset.map(|v| v * PATCH),
            })
        } else {
            None
        };
        let mut grid = Self {
            tile,
            border,
            grading: Default::default(),
        };
        if source.inset.is_none() && !grades.modifiers.is_empty() {
            grid.grading =
                super::grading::Grading::build(&grid, cell, spacing, source.spec.offset_y, grades)?;
        }
        Ok(grid)
    }

    // Interpolate the actual parent edge, including its quantisation.
    // A separately packed high-resolution file can use a different height range.
    pub fn height(&self, x: u16, z: u16) -> f32 {
        if let Some(b) = &self.border {
            if b.edge_distance(x, z) == 0 {
                let [u, v] = b.parent_point(x, z);
                return b.parent.surface(u, v);
            }
        }
        self.tile.height(x, z)
    }

    // The diagonal runs from (+1, 0) to (0, +1), as in triangles().
    pub(super) fn surface(&self, x: f32, z: f32) -> f32 {
        let [col, row] = [x, z].map(|p| {
            let index = genos_math::floor_i32(f64::from(p));
            u16::try_from(index.clamp(0, i32::from(CELL_M - 1))).unwrap_or(0)
        });
        let (u, v) = (x - f32::from(col), z - f32::from(row));
        let ne = self.height(col + 1, row);
        let sw = self.height(col, row + 1);
        if u + v <= 1.0 {
            let nw = self.height(col, row);
            nw + u * (ne - nw) + v * (sw - nw)
        } else {
            let se = self.height(col + 1, row + 1);
            se + (1.0 - v) * (ne - se) + (1.0 - u) * (sw - se)
        }
    }
}

impl Ground {
    pub(crate) fn height(&self, eye: [f32; 3]) -> Option<f32> {
        let terrain = self.terrain_height(eye)?;
        Some(self.obstacles.support_height(Vec3::new(eye[0], eye[1], eye[2]), terrain))
    }

    pub(super) fn terrain_height(&self, [x, y, z]: [f32; 3]) -> Option<f32> {
        if ![x, y, z].iter().all(|v| v.is_finite()) {
            return None;
        }
        // Children follow their parent. Only installed samples can drive
        // the camera, even while the worker builds the next window.
        for (source, s) in self.sources.iter().enumerate().rev() {
            if !s.spec.active_y.contains(&y) {
                continue;
            }
            let spacing = s.spacing(self.spacing_m);
            let cell = cell_at([x, z], spacing);
            if let Some(grid) = self.tiles.get(&(source, cell)) {
                let [ox, oz] = cell.map(|v| v as f32 * f32::from(CELL_M));
                let u = (x - ox * spacing) / spacing;
                let v = (z - oz * spacing) / spacing;
                let terrain = s.spec.offset_y
                    + grid
                        .grading
                        .height(u, v)
                        .unwrap_or_else(|| grid.surface(x / spacing - ox, z / spacing - oz));
                return Some(terrain);
            }
        }
        None
    }
}
