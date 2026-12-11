//! Octahedral bones in the Blender style, drawn over the mesh view.
//!
//! Each bone is a short wide base near the head that tapers to a point at the
//! tail, with a small sphere at each joint, shaded so it reads in 3D. Bones
//! sit on top of the mesh (x-ray) and fade when they pass behind it. A dashed
//! line joins a bone to its parent when the two do not meet.

use genos_gizmo::{Picture, Pixel};
use genos_scene::MeshSnapshot;
use genos_ui::{Paint, Rect};

use super::viewer_shade::float;
use super::Vec3;

/// Light grey of an unselected bone, before the face's light. Matches Blender's solid bone.
const GREY: [f32; 3] = [0.76, 0.77, 0.80];
/// Selected bone, the teal of a Blender pose-mode bone.
const SELECT: [f32; 3] = [0.28, 0.86, 0.58];
/// Hovered, not selected.
const HOVER: [f32; 3] = [0.92, 0.94, 0.96];
const DASH: [f32; 3] = [0.12, 0.12, 0.13];
const OUTLINE: [f32; 3] = [0.30, 0.31, 0.34];
/// Screen pixels a pick may miss the bone by.
const PICK: f32 = 16.0;
/// How far along the bone the wide waist sits, from the head.
const WAIST: f32 = 0.10;
/// Waist half-width as a fraction of the bone's length. Full width is 14%.
const HALF_WIDTH: f32 = 0.075;
/// Smallest waist half-width, in picture pixels, so a short bone still reads as a diamond.
const MIN_HALF_PX: f32 = 11.0;
/// Smallest joint sphere radius, in picture pixels.
const MIN_SPHERE_PX: f32 = 5.0;
/// Joint sphere radius as a fraction of the waist half-width.
const SPHERE: f32 = 0.7;
/// Picture pixels per bone-image pixel. Finer than the mesh fill, so the diamond is smooth.
const TEXEL: f32 = 1.0;
/// Most bone-image pixels along the longer side. A larger viewer gets coarser bone pixels, not a smaller picture.
const MAX_CELLS: f32 = 1600.0;
/// [`MAX_CELLS`] as a count, with room for a part pixel at the edge.
const CELL_LIMIT: usize = 1602;
const BEHIND: f32 = 0.38;

struct Raster<'a> {
    colour: &'a mut [[f32; 3]],
    alpha: &'a mut [f32],
    depth: &'a mut [f32],
    size: [usize; 2],
}

/// A bone the pointer is over, or that is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct BoneFocus {
    pub hovered: Option<u32>,
    pub selected: Option<u32>,
}


fn mul(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn bone_colour(index: u32, focus: BoneFocus) -> [f32; 3] {
    if focus.selected == Some(index) {
        SELECT
    } else if focus.hovered == Some(index) {
        HOVER
    } else {
        GREY
    }
}

fn light(picture: &Picture) -> Vec3 {
    (picture.right * -0.4 + picture.up * 0.7 - picture.forward * 0.6).normalize()
}

/// Six corners of an octahedral bone: head, four waist points, tail.
fn octahedron(head: Vec3, tail: Vec3, half: f32) -> Option<[Vec3; 6]> {
    let along = tail - head;
    let length = along.length();
    if length < 1.0e-5 {
        return None;
    }
    let axis = along / length;
    let hint = if axis.y.abs() < 0.9 { Vec3::new(0.0, 1.0, 0.0) } else { Vec3::new(1.0, 0.0, 0.0) };
    let side = axis.cross(hint);
    if side.length_squared() <= 1.0e-12 {
        return None;
    }
    let side = side.normalize();
    let up = axis.cross(side);
    let width = half.max(length * HALF_WIDTH);
    let waist = head + axis * (length * WAIST);
    Some([head, waist + side * width, waist + up * width, waist - side * width, waist - up * width, tail])
}

/// World metres for `pixels` at `point`, from `picture`.
fn world_for_pixels(picture: &Picture, point: Vec3, pixels: f32) -> f32 {
    let depth = picture.forward.dot(point - picture.eye).abs().max(0.05);
    picture.world_per_pixel(depth) * pixels
}

const FACES: [[usize; 3]; 8] = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1], [5, 2, 1], [5, 3, 2], [5, 4, 3], [5, 1, 4]];

fn point(bone: &genos_scene::SnapshotBone) -> (Vec3, Option<Vec3>) {
    let head = Vec3::new(bone.head[0], bone.head[1], bone.head[2]);
    let tail = bone.tail.map(|t| Vec3::new(t[0], t[1], t[2]));
    (head, tail)
}

fn at(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// The bone nearest `pointer` in the picture, if any is within [`PICK`] pixels.
pub(super) fn pick(snapshot: &MeshSnapshot, picture: &Picture, area: Rect, pointer: [f32; 2]) -> Option<u32> {
    let project = |point: Vec3| picture.project(point).map(|Pixel { x, y }| [area.x + x, area.y + y]);
    let mut best = (PICK, None);
    for (index, bone) in snapshot.bones.iter().enumerate() {
        let (head, tail) = point(bone);
        let some = u32::try_from(index).ok()?;
        let ends = match (project(head), tail.and_then(project)) {
            (Some(a), Some(b)) => [a, b],
            (Some(a), None) => [a, a],
            _ => continue,
        };
        let reach = segment_distance(pointer, ends[0], ends[1]);
        if reach < best.0 {
            best = (reach, Some(some));
        }
    }
    best.1
}

fn segment_distance(point: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [point[0] - a[0], point[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 <= 1.0e-8 { 0.0 } else { ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0.0, 1.0) };
    let dx = point[0] - (a[0] + t * ab[0]);
    let dy = point[1] - (a[1] + t * ab[1]);
    (dx * dx + dy * dy).sqrt()
}

/// Filled bones and the dashed parent links for `area`.
pub(super) fn draw(
    snapshot: &MeshSnapshot,
    picture: &Picture,
    area: Rect,
    focus: BoneFocus,
    mesh_depth: Option<(&[f32], [usize; 2])>,
) -> (Vec<Paint>, Vec<StrokeKind>) {
    if snapshot.bones.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let texel = bone_texel(area);
    let grid = bone_grid(picture, texel);
    let size = [cell(grid.width.ceil(), CELL_LIMIT).max(1), cell(grid.height.ceil(), CELL_LIMIT).max(1)];
    let (width, height) = (size[0], size[1]);
    let mut colour = vec![[0.0; 3]; width * height];
    let mut alpha = vec![0.0_f32; width * height];
    let mut depth = vec![f32::INFINITY; width * height];
    let light = light(picture);
    let mut outlines = Vec::new();
    {
    let mut raster = Raster { colour: &mut colour, alpha: &mut alpha, depth: &mut depth, size };
    for (index, bone) in snapshot.bones.iter().enumerate() {
        let Some(index) = u32::try_from(index).ok() else { continue };
        let (head, tail) = point(bone);
        let base = bone_colour(index, focus);
        if let Some(tail) = tail {
            let waist = head + (tail - head) * WAIST;
            let min_half = world_for_pixels(picture, waist, MIN_HALF_PX);
            if let Some(corners) = octahedron(head, tail, min_half) {
                fill_octahedron(&mut raster, &grid, corners, base, light, mesh_depth);
                outlines.extend(bone_outlines(corners, picture, area));
            }
            let half = ((tail - head).length() * HALF_WIDTH).max(min_half);
            fill_sphere(&mut raster, &grid, tail, (half * SPHERE).max(world_for_pixels(picture, tail, MIN_SPHERE_PX)), base, light, mesh_depth);
        }
        let radius = bone_radius(bone, snapshot, picture);
        fill_sphere(&mut raster, &grid, head, radius, base, light, mesh_depth);
    }
    }
    let paints = runs(&colour, &alpha, width, height, area, texel);
    let mut dashes = outlines;
    for bone in &snapshot.bones {
        let Some(parent) = bone.parent.and_then(|p| snapshot.bones.get(at(p))) else { continue };
        let from = parent.tail.map_or(Vec3::new(parent.head[0], parent.head[1], parent.head[2]), |t| Vec3::new(t[0], t[1], t[2]));
        let (head, _) = point(bone);
        if (head - from).length_squared() <= 1.0e-6 {
            continue;
        }
        let Some(a) = picture.project(from) else { continue };
        let Some(b) = picture.project(head) else { continue };
        dashes.extend(dash([area.x + a.x, area.y + a.y], [area.x + b.x, area.y + b.y], area));
    }
    (paints, dashes)
}

fn bone_radius(bone: &genos_scene::SnapshotBone, snapshot: &MeshSnapshot, picture: &Picture) -> f32 {
    let (head, tail) = point(bone);
    let half = if let Some(tail) = tail {
        (tail - head).length() * HALF_WIDTH
    } else {
        bone.parent
            .and_then(|p| snapshot.bones.get(at(p)))
            .and_then(|parent| parent.tail.map(|t| {
                let a = Vec3::new(parent.head[0], parent.head[1], parent.head[2]);
                (Vec3::new(t[0], t[1], t[2]) - a).length() * HALF_WIDTH
            }))
            .unwrap_or(0.03)
    };
    (half * SPHERE).max(world_for_pixels(picture, head, MIN_SPHERE_PX))
}

/// Picture pixels per bone-image pixel for `area`: [`TEXEL`], or coarser so the longer side fits in [`MAX_CELLS`].
fn bone_texel(area: Rect) -> f32 {
    (area.w.max(area.h) / MAX_CELLS).max(TEXEL)
}

/// The bone image's picture: the same eye, axes and lens as `picture`, scaled down by `texel`.
/// Only the pixel scale changes, so a point lands on the same spot of the area as in `picture`.
fn bone_grid(picture: &Picture, texel: f32) -> Picture {
    Picture { width: picture.width / texel, height: picture.height / texel, ..*picture }
}

fn bone_outlines(corners: [Vec3; 6], picture: &Picture, area: Rect) -> Vec<StrokeKind> {
    let project = |point: Vec3| picture.project(point).map(|Pixel { x, y }| [area.x + x, area.y + y]);
    let edges = [[0, 1], [0, 2], [0, 3], [0, 4], [1, 2], [2, 3], [3, 4], [4, 1], [5, 1], [5, 2], [5, 3], [5, 4]];
    let mut out = Vec::new();
    for [a, b] in edges {
        let (Some(a), Some(b)) = (project(corners[a]), project(corners[b])) else { continue };
        if let Some((a, b)) = clip(a, b, area) {
            out.push(StrokeKind { a, b, width: 1.15, color: OUTLINE });
        }
    }
    out
}

fn fill_octahedron(
    raster: &mut Raster,
    picture: &Picture,
    corners: [Vec3; 6],
    base: [f32; 3],
    light: Vec3,
    mesh_depth: Option<(&[f32], [usize; 2])>,
) {
    for face in FACES {
        let tri = [corners[face[0]], corners[face[1]], corners[face[2]]];
        let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
        if normal.length_squared() <= 1.0e-18 {
            continue;
        }
        let normal = normal.normalize();
        let facing = if normal.dot(picture.forward * -1.0) < 0.0 { normal * -1.0 } else { normal };
        let wrap = 0.5 + 0.5 * facing.dot(light);
        let shade = 0.84 + 0.20 * wrap;
        fill_triangle(raster, picture, tri, mul(base, shade), mesh_depth);
    }
}

fn fill_triangle(
    raster: &mut Raster,
    picture: &Picture,
    tri: [Vec3; 3],
    lit: [f32; 3],
    mesh_depth: Option<(&[f32], [usize; 2])>,
) {
    let [width, height] = raster.size;
    let Some(a) = picture.project(tri[0]) else { return };
    let Some(b) = picture.project(tri[1]) else { return };
    let Some(c) = picture.project(tri[2]) else { return };
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1.0e-6 {
        return;
    }
    let low = [a.x.min(b.x).min(c.x), a.y.min(b.y).min(c.y)];
    let high = [a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y)];
    if high[0] < 0.0 || high[1] < 0.0 || low[0] > picture.width || low[1] > picture.height {
        return;
    }
    let x0 = cell(low[0].max(0.0), width);
    let x1 = cell(high[0], width);
    let y0 = cell(low[1].max(0.0), height);
    let y1 = cell(high[1], height);
    let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
    if normal.length_squared() <= 1.0e-18 {
        return;
    }
    let normal = normal.normalize();
    for row in y0..=y1 {
        for column in x0..=x1 {
            let at = Pixel::new(float(column) + 0.5, float(row) + 0.5);
            let w0 = ((b.x - at.x) * (c.y - at.y) - (b.y - at.y) * (c.x - at.x)) / area;
            let w1 = ((c.x - at.x) * (a.y - at.y) - (c.y - at.y) * (a.x - at.x)) / area;
            if w0 < 0.0 || w1 < 0.0 || w0 + w1 > 1.0 {
                continue;
            }
            let ray = picture.ray(at);
            let toward = normal.dot(ray.direction);
            if toward.abs() < 1.0e-9 {
                continue;
            }
            let reach = normal.dot(tri[0] - ray.origin) / toward;
            if reach <= 0.0 {
                continue;
            }
            let slot = row * width + column;
            if reach >= raster.depth[slot] {
                continue;
            }
            raster.depth[slot] = reach;
            let cover = coverage(reach, column, row, raster.size, mesh_depth);
            raster.colour[slot] = lit;
            raster.alpha[slot] = cover;
        }
    }
}

fn fill_sphere(
    raster: &mut Raster,
    picture: &Picture,
    centre: Vec3,
    radius: f32,
    base: [f32; 3],
    light: Vec3,
    mesh_depth: Option<(&[f32], [usize; 2])>,
) {
    let [width, height] = raster.size;
    let Some(at) = picture.project(centre) else { return };
    let depth_m = picture.forward.dot(centre - picture.eye).max(1.0e-3);
    let pixels = (radius / picture.world_per_pixel(depth_m)).max(1.5);
    let x0 = cell((at.x - pixels).max(0.0), width);
    let x1 = cell(at.x + pixels, width);
    let y0 = cell((at.y - pixels).max(0.0), height);
    let y1 = cell(at.y + pixels, height);
    for row in y0..=y1 {
        for column in x0..=x1 {
            let dx = (float(column) + 0.5 - at.x) / pixels;
            let dy = (float(row) + 0.5 - at.y) / pixels;
            let r2 = dx * dx + dy * dy;
            if r2 > 1.0 {
                continue;
            }
            let z = (1.0 - r2).sqrt();
            let normal = (picture.right * dx + picture.up * -dy + picture.forward * -z).normalize();
            let wrap = 0.5 + 0.5 * normal.dot(light);
            let shade = 0.84 + 0.20 * wrap + 0.08 * normal.dot(light).max(0.0).powi(8);
            let slot = row * width + column;
            let reach = depth_m - z * radius;
            if reach >= raster.depth[slot] {
                continue;
            }
            raster.depth[slot] = reach;
            raster.colour[slot] = mul(base, shade);
            raster.alpha[slot] = coverage(reach, column, row, raster.size, mesh_depth);
        }
    }
}

fn coverage(reach: f32, column: usize, row: usize, size: [usize; 2], mesh_depth: Option<(&[f32], [usize; 2])>) -> f32 {
    let Some((mesh, [width, height])) = mesh_depth else { return 1.0 };
    if width == 0 || height == 0 || size[0] == 0 || size[1] == 0 {
        return 1.0;
    }
    let column = cell((float(column) + 0.5) / float(size[0]) * float(width), width);
    let row = cell((float(row) + 0.5) / float(size[1]) * float(height), height);
    if row >= height || column >= width {
        return 1.0;
    }
    let mesh = mesh[row * width + column];
    if !mesh.is_finite() || reach <= mesh {
        1.0
    } else {
        BEHIND
    }
}

fn cell(value: f32, size: usize) -> usize {
    let value = if value.is_finite() { value } else { 0.0 };
    (0..size).rev().find(|at| float(*at) <= value).unwrap_or(0)
}

fn runs(colour: &[[f32; 3]], alpha: &[f32], width: usize, height: usize, area: Rect, texel: f32) -> Vec<Paint> {
    let mut out = Vec::new();
    for row in 0..height {
        let mut column = 0;
        while column < width {
            let slot = row * width + column;
            let (tint, cover) = (colour[slot], alpha[slot]);
            let mut end = column + 1;
            while end < width {
                let next = row * width + end;
                if !same(colour[next], tint) || !bit_eq(alpha[next], cover) {
                    break;
                }
                end += 1;
            }
            if cover > 0.0 {
                let rect = Rect { x: area.x + float(column) * texel, y: area.y + float(row) * texel, w: float(end - column) * texel, h: texel };
                let w = rect.w.min(area.x + area.w - rect.x);
                let h = rect.h.min(area.y + area.h - rect.y);
                if w > 0.0 && h > 0.0 {
                    out.push(Paint { x: rect.x, y: rect.y, w, h, color: tint, alpha: cover });
                }
            }
            column = end;
        }
    }
    out
}

fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn bit_eq(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

/// A dashed segment, already in window pixels, cut to `area`.
pub(super) struct StrokeKind {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub color: [f32; 3],
}

fn dash(a: [f32; 2], b: [f32; 2], area: Rect) -> Vec<StrokeKind> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = (dx * dx + dy * dy).sqrt();
    if length < 2.0 {
        return Vec::new();
    }
    let (ux, uy) = (dx / length, dy / length);
    let mut out = Vec::new();
    let mut walked = 0.0;
    while walked < length {
        let start = walked;
        let end = (walked + 6.0).min(length);
        let p = [a[0] + ux * start, a[1] + uy * start];
        let q = [a[0] + ux * end, a[1] + uy * end];
        if let Some((p, q)) = clip(p, q, area) {
            out.push(StrokeKind { a: p, b: q, width: 1.2, color: DASH });
        }
        walked = end + 5.0;
    }
    out
}

fn clip(mut a: [f32; 2], mut b: [f32; 2], area: Rect) -> Option<([f32; 2], [f32; 2])> {
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    let delta = [b[0] - a[0], b[1] - a[1]];
    let edges = [(-delta[0], a[0] - area.x), (delta[0], area.x + area.w - a[0]), (-delta[1], a[1] - area.y), (delta[1], area.y + area.h - a[1])];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                low = low.max(t);
            } else {
                high = high.min(t);
            }
            if low > high {
                return None;
            }
        }
    }
    let from = a;
    a = [from[0] + low * delta[0], from[1] + low * delta[1]];
    b = [from[0] + high * delta[0], from[1] + high * delta[1]];
    Some((a, b))
}

/// The joint-limit lines of `snapshot` (`editor_anim_limits`), two pixels wide, cut to `area`.
pub(super) fn limit_strokes(snapshot: &MeshSnapshot, picture: &Picture, area: Rect) -> Vec<StrokeKind> {
    snapshot
        .limit_lines
        .iter()
        .filter_map(|line| {
            let a = picture.project(Vec3::new(line.a[0], line.a[1], line.a[2]))?;
            let b = picture.project(Vec3::new(line.b[0], line.b[1], line.b[2]))?;
            let (a, b) = clip([area.x + a.x, area.y + a.y], [area.x + b.x, area.y + b.y], area)?;
            Some(StrokeKind { a, b, width: 2.0, color: line.colour })
        })
        .collect()
}

/// Midpoint of a bone in window pixels, for its name.
pub(super) fn label_at(bone: &genos_scene::SnapshotBone, picture: &Picture, area: Rect) -> Option<[f32; 2]> {
    let (head, tail) = point(bone);
    let mid = match tail {
        Some(tail) => (head + tail) * 0.5,
        None => head,
    };
    let Pixel { x, y } = picture.project(mid)?;
    Some([area.x + x + 6.0, area.y + y - 8.0])
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "a test fixture has a known octahedron")]
mod tests {
    use super::*;
    use genos_scene::{MeshSnapshot, SnapshotBone};

    fn picture() -> Picture {
        Picture::looking(Vec3::new(0.0, 0.0, 4.0), Vec3::new(0.0, 0.0, -1.0), 80.0, 80.0, genos_gizmo::DEFAULT_VIEW_TAN, 0.0)
    }

    fn arm() -> MeshSnapshot {
        MeshSnapshot {
            bones: vec![
                SnapshotBone { name: "root".into(), head: [0.0, -1.0, 0.0], tail: Some([0.0, 0.0, 0.0]), parent: None },
                SnapshotBone { name: "tip".into(), head: [0.0, 0.0, 0.0], tail: Some([0.0, 1.0, 0.0]), parent: Some(0) },
                SnapshotBone { name: "ik".into(), head: [0.8, 0.2, 0.0], tail: Some([1.2, 0.2, 0.0]), parent: Some(0) },
            ],
            ..MeshSnapshot::default()
        }
    }

    #[test]
    fn a_limit_line_becomes_a_stroke_in_its_colour_through_the_picture() {
        let picture = picture();
        let area = Rect { x: 10.0, y: 20.0, w: 80.0, h: 80.0 };
        let line = genos_scene::SnapshotLimitLine { a: [0.0, 0.0, 0.0], b: [0.0, 0.5, 0.0], colour: [0.0, 0.9, 0.9] };
        let snapshot = MeshSnapshot { limit_lines: vec![line], ..arm() };
        let strokes = limit_strokes(&snapshot, &picture, area);
        assert_eq!(strokes.len(), 1);
        let (a, b) = (picture.project(Vec3::new(0.0, 0.0, 0.0)).unwrap(), picture.project(Vec3::new(0.0, 0.5, 0.0)).unwrap());
        assert!((strokes[0].a[0] - (area.x + a.x)).abs() < 1.0e-3 && (strokes[0].b[1] - (area.y + b.y)).abs() < 1.0e-3);
        assert_eq!(strokes[0].color, [0.0, 0.9, 0.9]);
        assert!(limit_strokes(&arm(), &picture, area).is_empty());
    }

    #[test]
    fn an_octahedron_is_wide_near_the_head_and_points_at_the_tail() {
        let head = Vec3::new(0.0, 0.0, 0.0);
        let tail = Vec3::new(0.0, 2.0, 0.0);
        let corners = octahedron(head, tail, 0.0).unwrap();
        assert_eq!(corners[0], head);
        assert_eq!(corners[5], tail);
        let waist = (corners[1] + corners[3]) * 0.5;
        assert!((waist.y - 2.0 * WAIST).abs() < 1.0e-5, "{}", waist.y);
        let width = (corners[1] - corners[3]).length() * 0.5;
        assert!((width - 2.0 * HALF_WIDTH).abs() < 1.0e-5, "{width}");
    }

    #[test]
    fn a_short_bone_is_widened_to_a_minimum_on_screen_width() {
        let head = Vec3::new(0.0, 0.0, 0.0);
        let tail = Vec3::new(0.0, 0.05, 0.0);
        let natural = octahedron(head, tail, 0.0).unwrap();
        let natural_w = (natural[1] - natural[3]).length() * 0.5;
        let min_half = 0.2;
        let wide = octahedron(head, tail, min_half).unwrap();
        let wide_w = (wide[1] - wide[3]).length() * 0.5;
        assert!(wide_w > natural_w && (wide_w - min_half).abs() < 1.0e-5, "{wide_w} {natural_w}");
    }

    /// Window pixels on the bone axis (the head, a third and two thirds along) that no filled bone pixel covers.
    fn axis_points_off_the_fill(area: Rect, eye: Vec3, forward: Vec3) -> Vec<[f32; 2]> {
        let (head, tail) = (Vec3::new(0.6, 0.1, 0.2), Vec3::new(0.9, 0.5, 0.1));
        let snapshot = MeshSnapshot {
            bones: vec![SnapshotBone { name: "arm".into(), head: [head.x, head.y, head.z], tail: Some([tail.x, tail.y, tail.z]), parent: None }],
            ..MeshSnapshot::default()
        };
        let picture = Picture::looking(eye, forward, area.w, area.h, genos_gizmo::DEFAULT_VIEW_TAN, 0.0);
        let (paints, _) = draw(&snapshot, &picture, area, BoneFocus::default(), None);
        assert!(!paints.is_empty(), "the bone fills");
        let covered = |at: [f32; 2]| paints.iter().any(|p| at[0] >= p.x - 1.0 && at[0] <= p.x + p.w + 1.0 && at[1] >= p.y - 1.0 && at[1] <= p.y + p.h + 1.0);
        [0.0, 1.0 / 3.0, 2.0 / 3.0]
            .into_iter()
            .filter_map(|t| picture.project(head + (tail - head) * t))
            .map(|Pixel { x, y }| [area.x + x, area.y + y])
            .filter(|at| !covered(*at))
            .collect()
    }

    #[test]
    fn the_solid_bone_lies_on_its_outline_in_a_wide_and_a_tall_viewer_from_two_angles() {
        let views = [
            (Vec3::new(0.0, 0.3, 4.0), Vec3::new(0.0, 0.0, -1.0)),
            (Vec3::new(3.0, 1.5, 2.5), Vec3::new(-0.75, -0.3, -0.6)),
        ];
        let areas = [
            Rect { x: 0.0, y: 0.0, w: 640.0, h: 360.0 },
            Rect { x: 37.0, y: 52.0, w: 2560.0, h: 1300.0 },
            Rect { x: 0.0, y: 30.0, w: 1200.0, h: 2100.5 },
        ];
        for area in areas {
            for (eye, forward) in views {
                let off = axis_points_off_the_fill(area, eye, forward);
                assert!(off.is_empty(), "area {area:?} eye {eye:?}: bone axis pixels {off:?} have no solid bone under them");
            }
        }
    }

    #[test]
    fn a_selected_bone_is_teal_and_a_disconnected_child_gets_a_dashed_link() {
        let snapshot = arm();
        let area = Rect { x: 0.0, y: 0.0, w: 80.0, h: 80.0 };
        let focus = BoneFocus { hovered: None, selected: Some(1) };
        let (paints, dashes) = draw(&snapshot, &picture(), area, focus, None);
        assert!(!paints.is_empty(), "the bones fill in");
        assert!(paints.iter().any(|p| (p.color[1] - SELECT[1]).abs() < 0.2 && p.color[1] > p.color[0]), "selected is teal");
        assert!(!dashes.is_empty(), "the ik bone is dashed to its parent");
        let picked = pick(&snapshot, &picture(), area, [40.0, 40.0]);
        assert!(picked.is_some(), "the pointer over the middle of the arm hits a bone");
    }
}
