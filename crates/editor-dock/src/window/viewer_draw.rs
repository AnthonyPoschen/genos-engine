//! The mesh viewer's picture: the panel's rectangles and the strokes of the
//! mesh, its overlays and its bones, projected through the viewer's own camera.
//!
//! The renderer draws strokes over rectangles, so a stroke is cut to the
//! picture's box and the panel keeps its text outside it.

use genos_gizmo::{Picture, Pixel, Stroke};
use genos_ui::{Paint, Rect};

use super::viewer::{Layout, Viewer, FRESH_FRAMES};
use super::{Editor, Vec3};
use crate::widgets::{fill, text, BUTTON, DIM, EDGE, FIELD, HOT, PANEL, ROW_H, SELECT, TEXT, TITLE};

const OK: [f32; 3] = [0.45, 0.85, 0.5];
const BAD: [f32; 3] = [1.0, 0.45, 0.4];
const AMBER: [f32; 3] = [1.0, 0.78, 0.2];
const WIRE: [f32; 3] = [0.35, 0.8, 0.95];
const SEAM: [f32; 3] = [1.0, 0.25, 0.2];
/// The most strokes the picture spends on the mesh.
const BUDGET: usize = 9000;

impl Editor {
    /// The panel's rectangles and strokes, or nothing when no viewer is open.
    pub(super) fn paint_viewer(&mut self, content: Rect) -> (Vec<Paint>, Vec<Stroke>) {
        self.refresh_viewer();
        let documents = self.mesh_source.map_or(0, |source| (source.names)().len());
        let Some(viewer) = self.viewer.as_mut() else { return (Vec::new(), Vec::new()) };
        let layout = Layout::new(content, documents);
        let shaded = if viewer.solid && !viewer.snapshot.faces.is_empty() { viewer.solid_paints(layout.area).to_vec() } else { Vec::new() };
        let viewer = &*viewer;
        let mut rects = Vec::new();
        paint_frame(&mut rects, viewer, &layout, &shaded);
        let strokes = if viewer.error.is_none() || !viewer.snapshot.positions.is_empty() { mesh_strokes(viewer, layout.area) } else { Vec::new() };
        (rects, strokes)
    }
}

fn paint_frame(rects: &mut Vec<Paint>, viewer: &Viewer, layout: &Layout, shaded: &[Paint]) {
    let edge = if viewer.fresh > 0 { AMBER } else { EDGE };
    fill(rects, Rect { x: layout.panel.x - 2.0, y: layout.panel.y - 2.0, w: layout.panel.w + 4.0, h: layout.panel.h + 4.0 }, edge);
    fill(rects, layout.panel, PANEL);
    fill(rects, layout.title, TITLE);
    let snapshot = &viewer.snapshot;
    let live = if viewer.fresh > 0 { format!("  updated x{}", viewer.updates) } else { String::new() };
    let title = format!("Mesh {}  rev {}  {}{live}", viewer.doc, snapshot.revision, snapshot.kind);
    text(rects, &title, layout.title.x + 6.0, layout.title.y + 3.0, if viewer.fresh > 0 { AMBER } else { TEXT }, layout.title.w - 40.0);
    fill(rects, layout.close, BUTTON);
    text(rects, "X", layout.close.x + 8.0, layout.close.y + 3.0, TEXT, 20.0);
    for (id, label, rect) in &layout.buttons {
        let on = match *id {
            "solid" => viewer.solid,
            "wire" => viewer.overlays.wire,
            "bones" => viewer.overlays.bones,
            "weights" => viewer.overlays.weights,
            "seams" => viewer.overlays.seams,
            _ => false,
        };
        fill(rects, *rect, if on { SELECT } else { BUTTON });
        text(rects, label, rect.x + 6.0, rect.y + 2.0, TEXT, rect.w);
    }
    fill(rects, layout.area, FIELD);
    rects.extend_from_slice(shaded);
    if let Some(error) = &viewer.error {
        text(rects, error, layout.area.x + 8.0, layout.area.y + 8.0, BAD, layout.area.w - 16.0);
    }
    let counts = format!("{} v  {} f  {} bones  {} seams", snapshot.positions.len(), snapshot.faces.len(), snapshot.bones.len(), snapshot.seams.len());
    text(rects, &counts, layout.area.x + 6.0, layout.area.y + layout.area.h - 18.0, DIM, layout.area.w - 12.0);
    let mut y = layout.checks.y + 2.0;
    for check in &snapshot.checks {
        let (mark, color) = if check.ok { ("ok ", OK) } else { ("BAD", BAD) };
        let row = format!("{mark} {:<9}{}", check.name, check.detail);
        text(rects, &row, layout.checks.x + 4.0, y + 2.0, color, layout.checks.w - 8.0);
        y += ROW_H;
    }
    if snapshot.checks.is_empty() {
        text(rects, "no checks ran", layout.checks.x + 4.0, y + 2.0, DIM, layout.checks.w - 8.0);
    }
    let _ = (HOT, FRESH_FRAMES);
}

/// Cut the segment to `area`. `None` when none of it is inside.
fn clip(mut a: [f32; 2], mut b: [f32; 2], area: Rect) -> Option<([f32; 2], [f32; 2])> {
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    let delta = [b[0] - a[0], b[1] - a[1]];
    let edges = [
        (-delta[0], a[0] - area.x),
        (delta[0], area.x + area.w - a[0]),
        (-delta[1], a[1] - area.y),
        (delta[1], area.y + area.h - a[1]),
    ];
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

/// A colour for the bone at `index`, spread round the hue circle.
fn hue(index: u32) -> [f32; 3] {
    let turn = f32::from(u16::try_from(index % 1000).unwrap_or(0)) * 0.618_034;
    let sector = turn.fract() * 6.0;
    let ramp = 1.0 - (sector % 2.0 - 1.0).abs();
    let [red, green, blue] = match sector {
        s if s < 1.0 => [1.0, ramp, 0.0],
        s if s < 2.0 => [ramp, 1.0, 0.0],
        s if s < 3.0 => [0.0, 1.0, ramp],
        s if s < 4.0 => [0.0, ramp, 1.0],
        s if s < 5.0 => [ramp, 0.0, 1.0],
        _ => [1.0, 0.0, ramp],
    };
    [0.25 + 0.75 * red, 0.25 + 0.75 * green, 0.25 + 0.75 * blue]
}

/// A snapshot index as a slice index.
fn at(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

fn mesh_strokes(viewer: &Viewer, area: Rect) -> Vec<Stroke> {
    let picture = viewer.camera.picture(area.w, area.h);
    let snapshot = &viewer.snapshot;
    let world = |at: usize| snapshot.positions.get(at).map(|p| Vec3::new(p[0], p[1], p[2]));
    let project = |point: Vec3, picture: &Picture| picture.project(point).map(|Pixel { x, y }| [area.x + x, area.y + y]);
    let mut strokes: Vec<Stroke> = Vec::new();
    let push = |strokes: &mut Vec<Stroke>, a: Option<[f32; 2]>, b: Option<[f32; 2]>, width: f32, color: [f32; 3]| {
        if let (Some(a), Some(b)) = (a, b) {
            if let Some((a, b)) = clip(a, b, area) {
                strokes.push(Stroke { a, b, width, color });
            }
        }
    };
    let eye = picture.eye;
    let light = (picture.right * -0.4 + picture.up * 0.7 - picture.forward * 0.6).normalize();
    if viewer.overlays.wire {
        for [a, b] in viewer.edges.iter().take(BUDGET) {
            if let (Some(wa), Some(wb)) = (world(at(*a)), world(at(*b))) {
                push(&mut strokes, project(wa, &picture), project(wb, &picture), 1.0, WIRE);
            }
        }
    } else if !viewer.solid {
        // Solid: the faces turned toward the eye, each edge shaded by its face.
        for face in snapshot.faces.iter().take(BUDGET / 3) {
            let points: Vec<Vec3> = face.iter().filter_map(|corner| world(at(*corner))).collect();
            if points.len() < 3 {
                continue;
            }
            let normal = (points[1] - points[0]).cross(points[2] - points[0]);
            if normal.length_squared() <= 0.0 {
                continue;
            }
            let normal = normal.normalize();
            if normal.dot(eye - points[0]) <= 0.0 {
                continue;
            }
            let shade = 0.28 + 0.62 * normal.dot(light).max(0.0);
            let colour = [shade * 0.82, shade * 0.88, shade];
            for at in 0..points.len() {
                let next = (at + 1) % points.len();
                push(&mut strokes, project(points[at], &picture), project(points[next], &picture), 1.5, colour);
            }
        }
    }
    if viewer.overlays.seams {
        for [a, b] in &snapshot.seams {
            if let (Some(wa), Some(wb)) = (world(at(*a)), world(at(*b))) {
                push(&mut strokes, project(wa, &picture), project(wb, &picture), 3.0, SEAM);
            }
        }
    }
    if viewer.overlays.weights {
        for (vertex, weight) in snapshot.weights.iter().enumerate() {
            let Some(point) = world(vertex).and_then(|point| project(point, &picture)) else { continue };
            let (colour, size) = match weight {
                Some((bone, amount)) => {
                    let amount = amount.clamp(0.0, 1.0);
                    let base = hue(*bone);
                    ([base[0] * (0.3 + 0.7 * amount), base[1] * (0.3 + 0.7 * amount), base[2] * (0.3 + 0.7 * amount)], 2.0 + 3.0 * amount)
                }
                None => ([0.4, 0.4, 0.42], 1.5),
            };
            push(&mut strokes, Some([point[0] - size, point[1]]), Some([point[0] + size, point[1]]), 2.0, colour);
            push(&mut strokes, Some([point[0], point[1] - size]), Some([point[0], point[1] + size]), 2.0, colour);
        }
    }
    if viewer.overlays.bones {
        for (index, bone) in snapshot.bones.iter().enumerate() {
            let head = Vec3::new(bone.head[0], bone.head[1], bone.head[2]);
            let colour = hue(u32::try_from(index).unwrap_or(0));
            let head_px = project(head, &picture);
            let tail = bone.tail.map(|t| Vec3::new(t[0], t[1], t[2]));
            let parent = bone.parent.and_then(|p| snapshot.bones.get(at(p)));
            if let Some(parent) = parent {
                let from = parent.tail.unwrap_or(parent.head);
                push(&mut strokes, project(Vec3::new(from[0], from[1], from[2]), &picture), head_px, 1.0, [0.6, 0.6, 0.6]);
            }
            match tail {
                Some(tail) => push(&mut strokes, head_px, project(tail, &picture), 4.0, colour),
                None => {
                    if let Some(at) = head_px {
                        push(&mut strokes, Some([at[0] - 5.0, at[1]]), Some([at[0] + 5.0, at[1]]), 3.0, colour);
                        push(&mut strokes, Some([at[0], at[1] - 5.0]), Some([at[0], at[1] + 5.0]), 3.0, colour);
                    }
                }
            }
        }
    }
    strokes
}
