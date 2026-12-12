//! The mesh viewer's picture: a full-window view, floating chrome, and the
//! strokes and bone fills of the document, projected through its own camera.
//!
//! The renderer draws strokes over rectangles. Chrome sits on top of the
//! picture so a still view is one image plus a few controls.

use genos_gizmo::{Picture, Pixel, Stroke};
use genos_ui::{Paint, Rect};

use super::viewer::{Layout, Viewer, FRESH_FRAMES};
use super::viewer_checks::Status;
use super::{Editor, Vec3};
use crate::widgets::{fill, text, BUTTON, DIM, FIELD, HOT, PANEL, ROW_H, SELECT, TEXT, TITLE};

const OK: [f32; 3] = [0.45, 0.85, 0.5];
const BAD: [f32; 3] = [1.0, 0.45, 0.4];
const AMBER: [f32; 3] = [1.0, 0.78, 0.2];
const WIRE: [f32; 3] = [0.35, 0.8, 0.95];
const SEAM: [f32; 3] = [1.0, 0.25, 0.2];
/// The most strokes the picture spends on the mesh.
const BUDGET: usize = 9000;

impl Editor {
    /// The full-screen view's rectangles and strokes, or nothing when it is closed.
    pub(super) fn paint_viewer(&mut self, content: Rect) -> (Vec<Paint>, Vec<Stroke>) {
        let documents = self.mesh_names().len();
        let drawer_rows = self.drawer_rows();
        let gpu = self.viewer_gpu;
        let Some(viewer) = self.viewer.as_mut() else { return (Vec::new(), Vec::new()) };
        // The GPU skins only a mesh without bone correctives; it draws any other one from the CPU's posed positions.
        let cpu_solid = viewer.solid && (!gpu || viewer.snapshot.has_correctives);
        if cpu_solid || viewer.overlays.wire || viewer.overlays.weights || viewer.overlays.seams {
            viewer.ensure_cpu_positions();
        }
        let layout = Layout::new(content, documents, viewer.more, viewer.checks_open, drawer_rows.len());
        let shaded = if gpu {
            if viewer.solid && !viewer.shown.faces.is_empty() {
                viewer.note_gpu_render(layout.area);
            }
            Vec::new()
        } else if viewer.solid && !viewer.shown.faces.is_empty() {
            viewer.solid_paints(layout.area).to_vec()
        } else {
            Vec::new()
        };
        let depth = if gpu { None } else { viewer.shade_depth() };
        let mut bone_paints = Vec::new();
        let mut bone_strokes = Vec::new();
        let picture = viewer.camera.picture(layout.area.w, layout.area.h);
        if viewer.overlays.bones {
            let (paints, dashes) = super::viewer_bones::draw(&viewer.shown, &picture, layout.area, viewer.focus(), depth);
            bone_paints = paints;
            bone_strokes = dashes
                .into_iter()
                .map(|dash| Stroke { a: dash.a, b: dash.b, width: dash.width, color: dash.color })
                .collect();
        }
        // The joint limits an agent or the Limits tab chose, over the bones.
        bone_strokes.extend(
            super::viewer_bones::limit_strokes(&viewer.shown, &picture, layout.area)
                .into_iter()
                .map(|line| Stroke { a: line.a, b: line.b, width: line.width, color: line.color }),
        );
        let viewer = &*viewer;
        let mut rects = Vec::new();
        paint_frame(&mut rects, viewer, &layout, &shaded, &bone_paints, !gpu);
        paint_drawer(&mut rects, &layout, &drawer_rows);
        if let Some(status) = self.mesh_load.status() {
            let line = Rect { x: content.x, y: content.y + content.h - 26.0, w: content.w, h: 26.0 };
            fill(&mut rects, line, PANEL);
            text(&mut rects, &status, line.x + 12.0, line.y + 4.0, if self.mesh_load.error.is_some() { BAD } else { AMBER }, line.w - 24.0);
        } else {
            let snapshot = &viewer.snapshot;
            let counts = format!("{} v  {} f  {} bones", snapshot.positions.len(), snapshot.faces.len(), snapshot.bones.len());
            text(&mut rects, &counts, content.x + 12.0, content.y + content.h - 22.0, DIM, content.w * 0.5);
        }
        let mut strokes = if viewer.error.is_none() || !viewer.shown.positions.is_empty() { mesh_strokes(viewer, layout.area) } else { Vec::new() };
        strokes.extend(bone_strokes);
        (rects, strokes)
    }
}

fn paint_frame(rects: &mut Vec<Paint>, viewer: &Viewer, layout: &Layout, shaded: &[Paint], bones: &[Paint], backdrop: bool) {
    if backdrop {
        // CPU path: dark fill sits behind the software-rasterized mesh.
        fill(rects, layout.area, [0.09, 0.10, 0.12]);
    }
    rects.extend_from_slice(shaded);
    rects.extend_from_slice(bones);
    if let Some(error) = &viewer.error {
        text(rects, error, layout.area.x + 14.0, layout.area.y + 40.0, BAD, layout.area.w - 28.0);
    }
    let snapshot = &viewer.snapshot;
    let title_color = if viewer.fresh > 0 { AMBER } else { TEXT };
    let live = if viewer.fresh > 0 { format!("  updated x{}", viewer.updates) } else { String::new() };
    let playing = viewer.clip.as_ref().map_or(String::new(), |clip| format!("  {} {clip} {:.2} s", if viewer.playing { "playing" } else { "held" }, viewer.time));
    let title = if viewer.doc.is_empty() { "Pick a mesh from the list".to_owned() } else { format!("{}  rev {}{live}{playing}", viewer.doc, snapshot.revision) };
    text(rects, &title, layout.title.x, layout.title.y + 3.0, title_color, layout.title.w);
    for (id, label, rect) in layout.buttons.iter().chain(layout.more.iter()) {
        let on = match *id {
            "solid" => viewer.solid,
            "wire" => viewer.overlays.wire,
            "bones" => viewer.overlays.bones,
            "weights" => viewer.overlays.weights,
            "seams" => viewer.overlays.seams,
            "names" => viewer.names,
            "view" => viewer.more,
            "checks" => viewer.checks_open,
            "meshes" | "slots" | "clips" | "versions" => viewer.drawer.map(super::viewer_panels::Drawer::name) == Some(*id),
            _ => false,
        };
        if *id != "close" && layout.more.iter().any(|(more, _, _)| more == id) {
            fill(rects, layout.more_box, PANEL);
        }
        fill(rects, *rect, if on { SELECT } else { BUTTON });
        text(rects, label, rect.x + 6.0, rect.y + 2.0, TEXT, rect.w - 4.0);
    }
    tooltip(rects, viewer, layout);
    if layout.checks.w > 0.0 {
        fill(rects, layout.checks, PANEL);
        let mut y = layout.checks.y + 4.0;
        let status = match &viewer.checks {
            Status::Deferred | Status::Running => Some(("Checking mesh...", AMBER)),
            Status::Failed(reason) => Some((reason.as_str(), BAD)),
            Status::Ready if snapshot.checks.is_empty() => Some(("no checks ran", DIM)),
            Status::Ready => None,
        };
        if let Some((message, color)) = status {
            text(rects, message, layout.checks.x + 8.0, y + 2.0, color, layout.checks.w - 16.0);
            y += ROW_H;
        }
        for check in &snapshot.checks {
            let (mark, color) = if check.ok { ("ok ", OK) } else { ("BAD", BAD) };
            let row = format!("{mark} {:<9}{}", check.name, check.detail);
            text(rects, &row, layout.checks.x + 8.0, y + 2.0, color, layout.checks.w - 16.0);
            y += ROW_H;
        }
    }
    names(rects, viewer, layout);
    let _ = (HOT, FRESH_FRAMES, FIELD, TITLE);
}

/// The open drawer: its panel and one row per line, the current choice lit.
fn paint_drawer(rects: &mut Vec<Paint>, layout: &Layout, rows: &[super::viewer_panels::DrawerRow]) {
    if layout.drawer.w <= 0.0 {
        return;
    }
    fill(rects, layout.drawer, PANEL);
    for (rect, line) in layout.rows.iter().zip(rows) {
        if line.on {
            fill(rects, *rect, SELECT);
        }
        let colour = if line.action.is_none() { DIM } else { TEXT };
        if let Some(share) = line.slider {
            text(rects, &line.label, rect.x + 6.0, rect.y + 2.0, colour, rect.w * 0.5 - 8.0);
            let share = f32::from(u16::try_from(share / 100).unwrap_or(10_000)) / 10_000.0;
            crate::widgets::slider(rects, super::viewer_panels::slider_track(*rect), share, &[], false);
        } else {
            text(rects, &line.label, rect.x + 6.0, rect.y + 2.0, colour, rect.w - 8.0);
        }
    }
}

fn tooltip(rects: &mut Vec<Paint>, viewer: &Viewer, layout: &Layout) {
    let [x, y] = viewer.pointer;
    let hit = layout.buttons.iter().chain(layout.more.iter()).find(|(_, _, rect)| super::inside(*rect, x, y));
    let Some((id, label, rect)) = hit else { return };
    let tip = match *id {
        "close" => "Close",
        "view" => "Overlays",
        "checks" => "Checks",
        "fit" => "Fit",
        "names" => "Bone names",
        _ => return,
    };
    if tip == *label {
        return;
    }
    let width = crate::widgets::text_width(tip) + 10.0;
    let at = Rect { x: rect.x, y: rect.y + rect.h + 4.0, w: width, h: ROW_H };
    fill(rects, at, PANEL);
    text(rects, tip, at.x + 5.0, at.y + 2.0, TEXT, at.w);
}

fn names(rects: &mut Vec<Paint>, viewer: &Viewer, layout: &Layout) {
    if !viewer.overlays.bones {
        return;
    }
    let picture = viewer.camera.picture(layout.area.w, layout.area.h);
    let mut items = Vec::new();
    for (index, bone) in viewer.shown.bones.iter().enumerate() {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        let rank = if viewer.selected == Some(index) {
            0
        } else if viewer.hovered == Some(index) {
            1
        } else if viewer.names {
            2
        } else {
            continue;
        };
        items.push((rank, index, bone));
    }
    items.sort_by_key(|(rank, index, _)| (*rank, *index));
    let mut placed = Vec::new();
    for (rank, _, bone) in items {
        let Some(base) = super::viewer_bones::label_at(bone, &picture, layout.area) else { continue };
        let width = crate::widgets::text_width(&bone.name) + 4.0;
        let height = crate::widgets::GLYPH_H + 2.0;
        let offsets = [
            [18.0, -10.0],
            [18.0, 8.0],
            [-width - 18.0, -10.0],
            [-width - 18.0, 8.0],
            [18.0, -26.0],
            [18.0, 24.0],
            [-width - 18.0, -26.0],
            [0.0, 36.0],
        ];
        let mut chosen = None;
        for offset in offsets {
            let rect = Rect { x: base[0] + offset[0], y: base[1] + offset[1], w: width, h: height };
            if !placed.iter().any(|other| overlaps(*other, rect)) {
                chosen = Some(rect);
                break;
            }
        }
        if chosen.is_none() && rank <= 1 {
            chosen = Some(Rect { x: base[0] + 18.0, y: base[1] - 10.0, w: width, h: height });
        }
        let Some(rect) = chosen else { continue };
        placed.push(rect);
        text(rects, &bone.name, rect.x, rect.y, TEXT, rect.w);
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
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
    let snapshot = &viewer.shown;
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
    if viewer.overlays.wire {
        for [a, b] in viewer.edges.iter().take(BUDGET) {
            if let (Some(wa), Some(wb)) = (world(at(*a)), world(at(*b))) {
                push(&mut strokes, project(wa, &picture), project(wb, &picture), 1.0, WIRE);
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
    strokes
}
