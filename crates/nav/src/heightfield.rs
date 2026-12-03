//! Solid heightfield, filters, compact spans, and radius erosion.
//!
//! An axis-aligned box becomes one solid interval per overlapped column.
//! The top of a box is horizontal, so the slope test is zero rise. Triangle
//! rasterisation of the cook's soup is a later input; the interval is the
//! same solid an AABB triangle pair would leave.

use crate::profile::AgentProfile;
use crate::tile::SolidBox;
use crate::{CELLS_PER_EDGE, CELL_HEIGHT_MM, CELL_MM};

const MAX_VOXEL: i32 = 0xffff;
const DIR_X: [i32; 4] = [-1, 0, 1, 0];
const DIR_Z: [i32; 4] = [0, 1, 0, -1];

#[derive(Clone, Copy)]
struct Span {
    smin: u16,
    smax: u16,
    walkable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Null,
    Walkable,
}

#[derive(Clone, Copy)]
pub(crate) struct CompactSpan {
    pub x: u16,
    pub z: u16,
    pub floor: u16,
    /// Exclusive ceiling voxel. `MAX_VOXEL` is open sky.
    pub ceiling: u16,
    pub area: Area,
    /// Absolute compact-span index, one per direction. 0 = -X, 1 = +Z, 2 = +X, 3 = -Z.
    pub con: [Option<u32>; 4],
    /// 0 is the null region. A real id is the 1-based span index that opened it.
    pub region: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    pub index: u32,
    pub count: u16,
}

pub(crate) struct Field {
    /// World X of cell column 0. A neighbour border shifts this west of the tile.
    pub origin_x: i32,
    /// World Z of cell row 0.
    pub origin_z: i32,
    pub width: u16,
    pub depth: u16,
    pub spans: Vec<CompactSpan>,
    pub(crate) cells: Vec<Cell>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum FieldError {
    /// A solid's vertical range does not fit in a `u16` voxel.
    Height,
}

struct Voxels {
    height: i32,
    climb: i32,
    radius: i32,
}

impl Field {
    fn cell(&self, x: i32, z: i32) -> Option<&Cell> {
        if x < 0 || z < 0 || x >= i32::from(self.width) || z >= i32::from(self.depth) {
            return None;
        }
        let index = x + z * i32::from(self.width);
        let index = usize::try_from(index).ok()?;
        self.cells.get(index)
    }
}

pub(crate) fn build_field(
    profile: AgentProfile,
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
    boxes: &[SolidBox],
) -> Result<Field, FieldError> {
    let voxels = Voxels {
        height: profile.height_voxels(),
        climb: profile.climb_voxels(),
        radius: profile.radius_cells(),
    };
    // One extra cell past the radius so the ledge and the chamfer erosion
    // land in the border. The tile edge itself stays walkable when the floor
    // continues, and stays a ledge when the neighbour is empty.
    let border = voxels.radius.saturating_add(1);
    let width = i32::from(CELLS_PER_EDGE)
        .checked_add(border.saturating_mul(2))
        .ok_or(FieldError::Height)?;
    let shift = border.checked_mul(CELL_MM).ok_or(FieldError::Height)?;
    let origin_x = origin_x.checked_sub(shift).ok_or(FieldError::Height)?;
    let origin_z = origin_z.checked_sub(shift).ok_or(FieldError::Height)?;
    let mut columns = rasterize(origin_x, origin_y, origin_z, width, boxes)?;
    filter_low_hanging(&mut columns, voxels.climb);
    filter_ledges(&mut columns, width, voxels.height, voxels.climb);
    filter_low_height(&mut columns, voxels.height);
    let width_u = u16::try_from(width).map_err(|_| FieldError::Height)?;
    let mut field = compact(&columns, width_u, voxels.height, voxels.climb)?;
    field.origin_x = origin_x;
    field.origin_z = origin_z;
    erode(&mut field, voxels.radius);
    null_border(&mut field, border);
    Ok(field)
}

fn null_border(field: &mut Field, border: i32) {
    if border <= 0 {
        return;
    }
    let interior_max = i32::from(field.width) - border;
    for span in &mut field.spans {
        let cell_x = i32::from(span.x);
        let cell_z = i32::from(span.z);
        if cell_x < border || cell_z < border || cell_x >= interior_max || cell_z >= interior_max {
            span.area = Area::Null;
        }
    }
}

fn rasterize(
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
    width: i32,
    boxes: &[SolidBox],
) -> Result<Vec<Vec<Span>>, FieldError> {
    let side = usize::try_from(width).map_err(|_| FieldError::Height)?;
    let n = side.checked_mul(side).ok_or(FieldError::Height)?;
    let mut columns = vec![Vec::new(); n];
    for solid in boxes {
        stamp_box(&mut columns, origin_x, origin_y, origin_z, width, *solid)?;
    }
    Ok(columns)
}

fn stamp_box(
    columns: &mut [Vec<Span>],
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
    width: i32,
    solid: SolidBox,
) -> Result<(), FieldError> {
    let (x0, x1) = column_range(solid.min_x().get(), solid.max_x().get(), origin_x, width);
    let (z0, z1) = column_range(solid.min_z().get(), solid.max_z().get(), origin_z, width);
    let smin = voxel_floor(solid.min_y().get(), origin_y).ok_or(FieldError::Height)?;
    let smax = voxel_ceil(solid.max_y().get(), origin_y).ok_or(FieldError::Height)?;
    if smin >= smax {
        return Ok(());
    }
    let smin = u16::try_from(smin).map_err(|_| FieldError::Height)?;
    let smax = u16::try_from(smax).map_err(|_| FieldError::Height)?;
    for z in z0..z1 {
        for x in x0..x1 {
            let index = usize::try_from(x + z * width).map_err(|_| FieldError::Height)?;
            add_span(&mut columns[index], smin, smax);
        }
    }
    Ok(())
}

fn column_range(min_mm: i32, max_mm: i32, origin: i32, edge: i32) -> (i32, i32) {
    let start = ((min_mm - origin).div_euclid(CELL_MM)).clamp(0, edge);
    let end_raw = (max_mm - origin).div_euclid(CELL_MM)
        + i32::from((max_mm - origin).rem_euclid(CELL_MM) != 0);
    let end = end_raw.clamp(0, edge);
    (start, end.max(start))
}

fn voxel_floor(y_mm: i32, origin_y: i32) -> Option<i32> {
    let rel = y_mm.checked_sub(origin_y)?;
    let voxel = rel.div_euclid(CELL_HEIGHT_MM);
    if (0..=MAX_VOXEL).contains(&voxel) {
        Some(voxel)
    } else {
        None
    }
}

fn voxel_ceil(y_mm: i32, origin_y: i32) -> Option<i32> {
    let rel = y_mm.checked_sub(origin_y)?;
    let floor = rel.div_euclid(CELL_HEIGHT_MM);
    let voxel = if rel.rem_euclid(CELL_HEIGHT_MM) == 0 {
        floor
    } else {
        floor.checked_add(1)?
    };
    if (0..=MAX_VOXEL).contains(&voxel) {
        Some(voxel)
    } else {
        None
    }
}

fn add_span(column: &mut Vec<Span>, smin: u16, smax: u16) {
    let mut span = Span {
        smin,
        smax,
        walkable: true,
    };
    let mut index = 0;
    while index < column.len() {
        let other = column[index];
        if other.smax < span.smin {
            index += 1;
            continue;
        }
        if span.smax < other.smin {
            break;
        }
        span.smin = span.smin.min(other.smin);
        span.smax = span.smax.max(other.smax);
        span.walkable = span.walkable || other.walkable;
        column.remove(index);
    }
    column.insert(index, span);
}

fn filter_low_hanging(columns: &mut [Vec<Span>], climb: i32) {
    for column in columns.iter_mut() {
        let mut previous_walkable = false;
        let mut previous_top = 0i32;
        for span in column.iter_mut() {
            let was_walkable = span.walkable;
            let top = i32::from(span.smax);
            if !was_walkable && previous_walkable && top - previous_top <= climb {
                span.walkable = true;
            }
            previous_walkable = was_walkable;
            previous_top = top;
        }
    }
}

fn filter_ledges(columns: &mut [Vec<Span>], width: i32, walkable_height: i32, climb: i32) {
    let mut clear = Vec::new();
    for z in 0..width {
        for x in 0..width {
            let linear = x + z * width;
            let linear_u = usize::try_from(linear).unwrap_or(0);
            let count = columns[linear_u].len();
            for index in 0..count {
                if ledge_span(columns, width, x, z, index, walkable_height, climb) {
                    clear.push((linear_u, index));
                }
            }
        }
    }
    for (linear, index) in clear {
        columns[linear][index].walkable = false;
    }
}

fn ledge_span(
    columns: &[Vec<Span>],
    width: i32,
    x: i32,
    z: i32,
    index: usize,
    walkable_height: i32,
    climb: i32,
) -> bool {
    let linear = usize::try_from(x + z * width).unwrap_or(0);
    let column = &columns[linear];
    let span = column[index];
    if !span.walkable {
        return false;
    }
    let floor = i32::from(span.smax);
    let ceiling = column
        .get(index + 1)
        .map_or(MAX_VOXEL, |next| i32::from(next.smin));
    let mut lowest_diff = MAX_VOXEL;
    let mut low_trav = floor;
    let mut high_trav = floor;
    for dir in 0..4 {
        let nx = x + DIR_X[dir];
        let nz = z + DIR_Z[dir];
        if nx < 0 || nz < 0 || nx >= width || nz >= width {
            lowest_diff = -climb - 1;
            break;
        }
        let nlinear = usize::try_from(nx + nz * width).unwrap_or(0);
        let neighbor = &columns[nlinear];
        let first_ceiling = neighbor
            .first()
            .map_or(MAX_VOXEL, |span| i32::from(span.smin));
        if ceiling.min(first_ceiling) - floor >= walkable_height {
            lowest_diff = -climb - 1;
            break;
        }
        for (nindex, nspan) in neighbor.iter().enumerate() {
            let nfloor = i32::from(nspan.smax);
            let nceiling = neighbor
                .get(nindex + 1)
                .map_or(MAX_VOXEL, |next| i32::from(next.smin));
            if ceiling.min(nceiling) - floor.max(nfloor) < walkable_height {
                continue;
            }
            let diff = nfloor - floor;
            lowest_diff = lowest_diff.min(diff);
            if diff.abs() <= climb {
                low_trav = low_trav.min(nfloor);
                high_trav = high_trav.max(nfloor);
            } else if diff < -climb {
                break;
            }
        }
    }
    lowest_diff < -climb || high_trav - low_trav > climb
}

fn filter_low_height(columns: &mut [Vec<Span>], walkable_height: i32) {
    for column in columns.iter_mut() {
        let count = column.len();
        for index in 0..count {
            let floor = i32::from(column[index].smax);
            let ceiling = column
                .get(index + 1)
                .map_or(MAX_VOXEL, |next| i32::from(next.smin));
            if ceiling - floor < walkable_height {
                column[index].walkable = false;
            }
        }
    }
}

fn compact(
    columns: &[Vec<Span>],
    width: u16,
    walkable_height: i32,
    climb: i32,
) -> Result<Field, FieldError> {
    let cells_len = usize::from(width)
        .checked_mul(usize::from(width))
        .ok_or(FieldError::Height)?;
    let mut cells = vec![Cell { index: 0, count: 0 }; cells_len];
    let mut spans = Vec::new();
    for z in 0..i32::from(width) {
        for x in 0..i32::from(width) {
            let linear =
                usize::try_from(x + z * i32::from(width)).map_err(|_| FieldError::Height)?;
            let start = u32::try_from(spans.len()).map_err(|_| FieldError::Height)?;
            let column = &columns[linear];
            for (index, span) in column.iter().enumerate() {
                if !span.walkable {
                    continue;
                }
                let ceiling = column
                    .get(index + 1)
                    .map_or(MAX_VOXEL, |next| i32::from(next.smin));
                let ceiling = u16::try_from(ceiling).map_err(|_| FieldError::Height)?;
                spans.push(CompactSpan {
                    x: u16::try_from(x).map_err(|_| FieldError::Height)?,
                    z: u16::try_from(z).map_err(|_| FieldError::Height)?,
                    floor: span.smax,
                    ceiling,
                    area: Area::Walkable,
                    con: [None; 4],
                    region: 0,
                });
            }
            let count = u16::try_from(spans.len() - usize::try_from(start).unwrap_or(0))
                .map_err(|_| FieldError::Height)?;
            cells[linear] = Cell {
                index: start,
                count,
            };
        }
    }
    link(&mut spans, &cells, width, walkable_height, climb);
    Ok(Field {
        origin_x: 0,
        origin_z: 0,
        width,
        depth: width,
        spans,
        cells,
    })
}

fn link(spans: &mut [CompactSpan], cells: &[Cell], width: u16, walkable_height: i32, climb: i32) {
    let mut links = vec![[None; 4]; spans.len()];
    for (index, span) in spans.iter().enumerate() {
        for dir in 0..4 {
            let nx = i32::from(span.x) + DIR_X[dir];
            let nz = i32::from(span.z) + DIR_Z[dir];
            if nx < 0 || nz < 0 || nx >= i32::from(width) || nz >= i32::from(width) {
                continue;
            }
            let linear = usize::try_from(nx + nz * i32::from(width)).unwrap_or(0);
            let cell = &cells[linear];
            let start = usize::try_from(cell.index).unwrap_or(0);
            let count = usize::from(cell.count);
            for offset in 0..count {
                let neighbor = &spans[start + offset];
                let bot = i32::from(span.floor).max(i32::from(neighbor.floor));
                let top = i32::from(span.ceiling).min(i32::from(neighbor.ceiling));
                let step = i32::from(neighbor.floor) - i32::from(span.floor);
                if top - bot >= walkable_height && step.abs() <= climb {
                    links[index][dir] = u32::try_from(start + offset).ok();
                    break;
                }
            }
        }
    }
    for (span, link) in spans.iter_mut().zip(links) {
        span.con = link;
    }
}

fn erode(field: &mut Field, radius_cells: i32) {
    if radius_cells <= 0 {
        return;
    }
    let mut dist = vec![u16::MAX; field.spans.len()];
    mark_boundaries(field, &mut dist);
    chamfer(field, &mut dist);
    let threshold = radius_cells.saturating_mul(2);
    let threshold = u16::try_from(threshold).unwrap_or(u16::MAX);
    for (span, distance) in field.spans.iter_mut().zip(dist) {
        if distance < threshold {
            span.area = Area::Null;
        }
    }
}

fn mark_boundaries(field: &Field, dist: &mut [u16]) {
    for (index, span) in field.spans.iter().enumerate() {
        if span.area != Area::Walkable {
            dist[index] = 0;
            continue;
        }
        let mut neighbors = 0;
        for dir in 0..4 {
            if let Some(ai) = span.con[dir] {
                let neighbor = usize::try_from(ai).unwrap_or(0);
                if field.spans[neighbor].area == span.area {
                    neighbors += 1;
                }
            }
        }
        if neighbors != 4 {
            dist[index] = 0;
        }
    }
}

fn chamfer(field: &Field, dist: &mut [u16]) {
    pass_forward(field, dist);
    pass_backward(field, dist);
}

fn pass_forward(field: &Field, dist: &mut [u16]) {
    let width = i32::from(field.width);
    for z in 0..width {
        for x in 0..width {
            relax_cell(field, dist, x, z, 0, 3);
        }
    }
}

fn pass_backward(field: &Field, dist: &mut [u16]) {
    let width = i32::from(field.width);
    for z in (0..width).rev() {
        for x in (0..width).rev() {
            relax_cell(field, dist, x, z, 2, 1);
        }
    }
}

/// Orthogonal step is 2 and diagonal step is 3, matching the chamfer Recast uses
/// so a radius in cells compares against `distance < radius * 2`.
fn relax_cell(field: &Field, dist: &mut [u16], x: i32, z: i32, dir_a: usize, dir_b: usize) {
    let Some(cell) = field.cell(x, z) else {
        return;
    };
    let start = usize::try_from(cell.index).unwrap_or(0);
    let count = usize::from(cell.count);
    for offset in 0..count {
        let index = start + offset;
        let span = &field.spans[index];
        if let Some(ai) = span.con[dir_a] {
            relax_from(field, dist, index, ai, 2);
            let neighbor = usize::try_from(ai).unwrap_or(0);
            if let Some(aai) = field.spans[neighbor].con[dir_b] {
                relax_from(field, dist, index, aai, 3);
            }
        }
        if let Some(ai) = span.con[dir_b] {
            relax_from(field, dist, index, ai, 2);
            let neighbor = usize::try_from(ai).unwrap_or(0);
            let diag = (dir_a + 2) % 4;
            if let Some(aai) = field.spans[neighbor].con[diag] {
                relax_from(field, dist, index, aai, 3);
            }
        }
    }
}

fn relax_from(field: &Field, dist: &mut [u16], index: usize, from: u32, step: u16) {
    let source = usize::try_from(from).unwrap_or(0);
    if field.spans[source].area != field.spans[index].area {
        return;
    }
    let next = dist[source].saturating_add(step);
    if next < dist[index] {
        dist[index] = next;
    }
}

pub(crate) fn tile_origin(tile_x: i32, tile_z: i32) -> Option<(i32, i32)> {
    let edge = crate::TILE_EDGE_MM;
    Some((tile_x.checked_mul(edge)?, tile_z.checked_mul(edge)?))
}
