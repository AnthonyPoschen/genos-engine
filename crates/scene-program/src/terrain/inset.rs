//! A fine grid replaces exactly one 64-interval patch. Its cells and the
//! visibility of the parent patch change together in a single stream batch.
use super::{cell_at, Cell, Key, Source, Stream, Tiles, Wanted, CELL_M, PATCH, SIDE};
use genos_math::Vec3;
use genos_terrain::{Terrain, Tile};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Inset {
    pub parent: usize,
    pub cell: Cell,
    pub patch: usize,
    divisions: i32,
}

impl Inset {
    pub fn new(parent: usize, base: &Terrain, data: &Terrain) -> Result<Self, String> {
        let [nx, nz] = data.cells();
        if nx != nz || !matches!(nx, 1 | 2 | 4) {
            return Err("insets must be a square of 1, 2 or 4 cells per side".into());
        }
        let divisions = i32::try_from(nx).map_err(|_| "inset too large")?;
        let origin = data.origin();
        if origin.iter().any(|v| v.rem_euclid(divisions) != 0) {
            return Err("inset origin must align with a whole parent patch".into());
        }
        let side = i32::from(SIDE);
        let coords = origin.map(|v| v / divisions);
        let cell = coords.map(|v| v.div_euclid(side));
        if !base.contains(cell) {
            return Err("inset is outside its parent terrain".into());
        }
        let [x, z] = coords.map(|v| v.rem_euclid(side));
        Ok(Self {
            parent,
            cell,
            patch: (z * side + x) as usize,
            divisions,
        })
    }

    fn factor(self) -> i32 {
        self.divisions * i32::from(SIDE)
    }
}

impl Source {
    pub fn spacing(&self, metres: f32) -> f32 {
        self.inset.map_or(metres, |i| metres / i.factor() as f32)
    }

    pub fn active(&self, [x, y, z]: [f32; 3], metres: f32) -> bool {
        if !self.spec.active_y.contains(&y) {
            return false;
        }
        let Some(i) = self.inset else { return true };
        // One patch of lead time on every side. The parent is always at
        // full resolution here, including across negative cell boundaries.
        let width = f32::from(PATCH) * metres;
        let [left, top] = self.data.origin().map(|o| (o / i.divisions) as f32 * width);
        let [low, high] = self.data.height_m().map(|h| h + self.spec.offset_y);
        (left - width..=left + 2.0 * width).contains(&x)
            && (top - width..=top + 2.0 * width).contains(&z)
            && (low - width..=high + width).contains(&y)
    }

    pub fn request(&self, source: usize, wanted: &mut Wanted) {
        let [x, z] = self.data.origin();
        let Some(inset) = self.inset else { return };
        for row in 0..inset.divisions {
            for col in 0..inset.divisions {
                wanted.insert(Key {
                    source,
                    cell: [x + col, z + row],
                    step: 1,
                });
            }
        }
    }
}

struct Border {
    parent: Arc<Grid>,
    start: Cell,
    factor: i32,
    width: i32,
    offset: Cell,
}

pub(super) struct Grid {
    pub tile: Tile,
    border: Option<Border>,
}

impl Grid {
    pub fn load(source: &Source, cell: Cell, loaded: &Tiles) -> Result<Self, String> {
        let tile = source.data.load_cell(cell)?;
        let border = if let Some(i) = source.inset {
            let parent = loaded
                .get(&(i.parent, i.cell))
                .ok_or("missing inset parent")?;
            let origin = source.data.origin();
            let index = i32::try_from(i.patch).map_err(|_| "invalid patch index")?;
            let offset = [index % i32::from(SIDE), index / i32::from(SIDE)];
            Some(Border {
                parent: Arc::clone(parent),
                start: [0, 1].map(|a| (cell[a] - origin[a]) * i32::from(CELL_M)),
                factor: i.factor(),
                width: i.divisions * i32::from(CELL_M),
                offset: offset.map(|v| v * i32::from(PATCH)),
            })
        } else {
            None
        };
        Ok(Self { tile, border })
    }

    // Interpolate the actual parent edge, including its quantisation.
    // A separately packed high-resolution file can use a different height range.
    pub fn height(&self, x: u16, z: u16) -> f32 {
        if let Some(b) = &self.border {
            let u = b.start[0] + i32::from(x);
            let v = b.start[1] + i32::from(z);
            if u == 0 || v == 0 || u == b.width || v == b.width {
                let [left, top] = b.offset;
                return b.parent.surface(
                    left as f32 + u as f32 / b.factor as f32,
                    top as f32 + v as f32 / b.factor as f32,
                );
            }
        }
        self.tile.height(x, z)
    }

    // The diagonal runs from (+1, 0) to (0, +1), as in triangles().
    fn surface(&self, x: f32, z: f32) -> f32 {
        let col = (x as u16).min(CELL_M - 1);
        let row = (z as u16).min(CELL_M - 1);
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

impl Stream {
    pub(crate) fn height(&self, [x, y, z]: [f32; 3]) -> Option<f32> {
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
                let terrain = s.spec.offset_y + grid.surface(x / spacing - ox, z / spacing - oz);
                let at = Vec3::new(x, terrain, z);
                return Some(self.obstacles.ground_height(at).unwrap_or(terrain));
            }
        }
        None
    }
}
