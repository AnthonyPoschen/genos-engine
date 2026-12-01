//! Contours around monotone regions, simplified to a one-cell error.
//!
//! A tie in the deviation keeps the vertex with the lower `(x, z)`. Recast
//! keeps the first maximum along a lexically ordered walk. The published
//! vertex is still a cell corner; millimetres are applied when the polygon
//! is stored.

use crate::heightfield::{Area, Field};

#[derive(Clone, Copy)]
pub(crate) struct RawPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Neighbour region across the edge that produced this corner. 0 is an
    /// outer edge.
    pub portal: u32,
}

#[derive(Clone)]
pub(crate) struct Contour {
    pub region: u32,
    pub points: Vec<RawPoint>,
}

pub(crate) fn build_contours(field: &Field) -> Result<Vec<Contour>, ()> {
    let mut flags = vec![0u8; field.spans.len()];
    mark_boundaries(field, &mut flags);
    let mut contours = Vec::new();
    for index in 0..field.spans.len() {
        if flags[index] == 0 {
            continue;
        }
        let region = field.spans[index].region;
        let raw = walk(field, &mut flags, index)?;
        let points = simplify(&raw);
        if points.len() >= 3 {
            contours.push(Contour { region, points });
        }
    }
    Ok(contours)
}

fn mark_boundaries(field: &Field, flags: &mut [u8]) {
    for (index, span) in field.spans.iter().enumerate() {
        if span.area != Area::Walkable || span.region == 0 {
            continue;
        }
        for dir in 0..4 {
            let boundary = match span.con[dir] {
                None => true,
                Some(ai) => {
                    let neighbor = usize::try_from(ai).unwrap_or(0);
                    let other = &field.spans[neighbor];
                    other.area != Area::Walkable || other.region != span.region
                }
            };
            if boundary {
                flags[index] |= 1 << dir;
            }
        }
    }
}

fn walk(field: &Field, flags: &mut [u8], start: usize) -> Result<Vec<RawPoint>, ()> {
    let mut dir = 0u8;
    while dir < 4 && flags[start] & (1 << dir) == 0 {
        dir += 1;
    }
    if dir == 4 {
        return Ok(Vec::new());
    }
    let start_dir = dir;
    let mut index = start;
    let mut x = i32::from(field.spans[start].x);
    let mut z = i32::from(field.spans[start].z);
    let mut points = Vec::new();
    let limit = field.spans.len().saturating_mul(8).max(8);
    for _ in 0..limit {
        if flags[index] & (1 << dir) != 0 {
            let height = i32::from(corner_height(field, index, dir));
            let (px, pz) = corner(x, z, dir);
            let portal = portal_region(field, index, dir);
            points.push(RawPoint {
                x: px,
                y: height,
                z: pz,
                portal,
            });
            flags[index] &= !(1 << dir);
            dir = (dir + 1) & 3;
        } else {
            let Some(next) = step_to_neighbor(field, index, x, z, dir) else {
                return Err(());
            };
            index = next.0;
            x = next.1;
            z = next.2;
            dir = (dir + 3) & 3;
        }
        if index == start && dir == start_dir {
            return Ok(points);
        }
    }
    Err(())
}

fn corner(x: i32, z: i32, dir: u8) -> (i32, i32) {
    match dir {
        0 => (x, z + 1),
        1 => (x + 1, z + 1),
        2 => (x + 1, z),
        _ => (x, z),
    }
}

fn portal_region(field: &Field, index: usize, dir: u8) -> u32 {
    let Some(ai) = field.spans[index].con[usize::from(dir)] else {
        return 0;
    };
    let neighbor = usize::try_from(ai).unwrap_or(0);
    let other = &field.spans[neighbor];
    if other.area == Area::Walkable {
        other.region
    } else {
        0
    }
}

fn step_to_neighbor(
    field: &Field,
    index: usize,
    x: i32,
    z: i32,
    dir: u8,
) -> Option<(usize, i32, i32)> {
    let ai = field.spans[index].con[usize::from(dir)]?;
    let next = usize::try_from(ai).ok()?;
    let dx = match dir {
        0 => -1,
        2 => 1,
        _ => 0,
    };
    let dz = match dir {
        1 => 1,
        3 => -1,
        _ => 0,
    };
    Some((next, x + dx, z + dz))
}

fn corner_height(field: &Field, index: usize, dir: u8) -> u16 {
    let dir_p = usize::from((dir + 1) & 3);
    let dir = usize::from(dir);
    let mut height = field.spans[index].floor;
    if let Some(ai) = field.spans[index].con[dir] {
        let neighbor = usize::try_from(ai).unwrap_or(0);
        height = height.max(field.spans[neighbor].floor);
        if let Some(ai2) = field.spans[neighbor].con[dir_p] {
            let far = usize::try_from(ai2).unwrap_or(0);
            height = height.max(field.spans[far].floor);
        }
    }
    if let Some(ai) = field.spans[index].con[dir_p] {
        let neighbor = usize::try_from(ai).unwrap_or(0);
        height = height.max(field.spans[neighbor].floor);
        if let Some(ai2) = field.spans[neighbor].con[dir] {
            let far = usize::try_from(ai2).unwrap_or(0);
            height = height.max(field.spans[far].floor);
        }
    }
    height
}

fn simplify(raw: &[RawPoint]) -> Vec<RawPoint> {
    if raw.len() < 3 {
        return Vec::new();
    }
    let mut seeds = seed_points(raw);
    let mut i = 0;
    while i < seeds.len() {
        let next = (i + 1) % seeds.len();
        let from = seeds[i];
        let to = seeds[next];
        if !outer_edge(raw, from, to) {
            i += 1;
            continue;
        }
        if let Some(at) = farthest(raw, from, to) {
            seeds.insert(i + 1, at);
        } else {
            i += 1;
        }
    }
    let mut points = Vec::with_capacity(seeds.len());
    for index in seeds {
        points.push(raw[index]);
    }
    strip(&mut points);
    points
}

fn seed_points(raw: &[RawPoint]) -> Vec<usize> {
    let mut seeds = Vec::new();
    let portals = raw.iter().any(|point| point.portal != 0);
    if portals {
        for (index, point) in raw.iter().enumerate() {
            let next = raw[(index + 1) % raw.len()];
            if point.portal != next.portal {
                seeds.push(index);
            }
        }
    }
    if !seeds.is_empty() {
        return seeds;
    }
    let mut low = 0usize;
    let mut high = 0usize;
    for (index, point) in raw.iter().enumerate() {
        if point.x < raw[low].x || (point.x == raw[low].x && point.z < raw[low].z) {
            low = index;
        }
        if point.x > raw[high].x || (point.x == raw[high].x && point.z > raw[high].z) {
            high = index;
        }
    }
    seeds.push(low);
    if high != low {
        seeds.push(high);
    }
    seeds
}

fn outer_edge(raw: &[RawPoint], from: usize, to: usize) -> bool {
    let next = (from + 1) % raw.len();
    // A portal segment is seeded at the region change and is not re-cut.
    raw[next].portal == 0 || from == to
}

/// Index of the raw point whose distance to the segment exceeds one cell.
/// Equal distances keep the lower `(x, z)`.
fn farthest(raw: &[RawPoint], from: usize, to: usize) -> Option<usize> {
    let start = raw[from];
    let end = raw[to];
    let mut cursor = (from + 1) % raw.len();
    let mut best: Option<(i128, i32, i32, usize)> = None;
    while cursor != to {
        let point = raw[cursor];
        let over = deviation(point.x, point.z, start.x, start.z, end.x, end.z);
        if let Some(num) = over {
            let replace = match best {
                None => true,
                Some((best_num, bx, bz, _)) => {
                    num > best_num
                        || (num == best_num && (point.x < bx || (point.x == bx && point.z < bz)))
                }
            };
            if replace {
                best = Some((num, point.x, point.z, cursor));
            }
        }
        cursor = (cursor + 1) % raw.len();
    }
    best.map(|(_, _, _, index)| index)
}

/// `Some(numerator)` when the squared distance is greater than one cell.
/// The numerator is `dist^2 * len^2`, so it orders points on one segment.
fn deviation(px: i32, pz: i32, ax: i32, az: i32, bx: i32, bz: i32) -> Option<i128> {
    let abx = i128::from(bx - ax);
    let abz = i128::from(bz - az);
    let apx = i128::from(px - ax);
    let apz = i128::from(pz - az);
    let len2 = abx * abx + abz * abz;
    if len2 == 0 {
        let num = apx * apx + apz * apz;
        return (num > 1).then_some(num);
    }
    let mut t = apx * abx + apz * abz;
    if t < 0 {
        t = 0;
    } else if t > len2 {
        t = len2;
    }
    let dx = apx * len2 - t * abx;
    let dz = apz * len2 - t * abz;
    let num = dx * dx + dz * dz;
    let limit = len2 * len2;
    (num > limit).then_some(num)
}

fn strip(points: &mut Vec<RawPoint>) {
    if points.len() < 3 {
        points.clear();
        return;
    }
    let mut kept = Vec::with_capacity(points.len());
    let count = points.len();
    for index in 0..count {
        let prev = points[(index + count - 1) % count];
        let curr = points[index];
        let next = points[(index + 1) % count];
        let duplicate = curr.x == prev.x && curr.z == prev.z;
        let collinear = cross(prev, curr, next) == 0;
        if !duplicate && !collinear {
            kept.push(curr);
        }
    }
    *points = kept;
}

fn cross(a: RawPoint, b: RawPoint, c: RawPoint) -> i64 {
    let abx = i64::from(b.x - a.x);
    let abz = i64::from(b.z - a.z);
    let acx = i64::from(c.x - a.x);
    let acz = i64::from(c.z - a.z);
    abx * acz - acx * abz
}
