//! Edit one local terrain grade at a time. Preserve the source terrain and
//! reject writes if another editor changed the sidecar since we opened it.
use crate::grass_brush::hit;
use genos_editor_dock::{EditorInput, EditorKey};
use genos_gizmo::{Picture, Pixel};
use genos_render::{ScreenLine, ScreenRect};
use genos_scene::Vec3;
use genos_scene_program::LiveScene;
use genos_terrain::grade::{Grades, Modifier};
use genos_ui::{Rect, WorkspaceFont};
use std::path::Path;

type Point = [f32; 2];
const MINT: [f32; 3] = [0.42, 0.97, 0.87];
const DARK: [f32; 3] = [0.087, 0.165, 0.227];
const PAGE: usize = 9;
#[derive(Clone, Copy)]
enum Action {
    Block,
    Toggle,
    New,
    Pad,
    Surface,
    Mode,
    Select(usize),
    Frame,
    Prev,
    Next,
    Cancel,
    Change(Field, i16),
    Tint,
    Pop,
    Save,
    Delete,
    Confirm,
    Reload,
}
#[derive(Clone, Copy)]
enum Field {
    Height,
    X,
    Z,
    Width,
    Spacing,
    Priority,
    Channel(usize),
}

#[derive(Default)]
struct Edit {
    saved: Grades,
    draft: Option<Modifier>,
    drawing: bool,
    picking: bool,
}

impl Edit {
    fn create(&mut self) {
        let mut n = self.saved.modifiers.len() + 1;
        while self
            .saved
            .modifiers
            .iter()
            .any(|m| m.id == format!("Grade {n}"))
        {
            n += 1;
        }
        self.draft = Some(Modifier {
            id: format!("Grade {n}"),
            ..Default::default()
        });
        self.drawing = true;
    }
    fn change(&mut self, f: Field, dir: i16, large: bool) {
        let Some(m) = &mut self.draft else {
            return;
        };
        let step = dir * if large { 10 } else { 1 };
        let d = f32::from(step);
        match f {
            Field::Height => m.height += 0.01 * d,
            Field::Width => m.falloff = (m.falloff + 0.1 * d).max(0.),
            Field::X => m.slope[0] += d * 0.001,
            Field::Z => m.slope[1] += d * 0.001,
            Field::Spacing => {
                m.spacing = (m.spacing * if dir > 0 { 2. } else { 0.5 }).clamp(0.078_125, 20.);
            }
            Field::Priority => m.priority = m.priority.saturating_add(i32::from(step)),
            Field::Channel(i) => {
                if let Some(c) = &mut m.color {
                    c[i] = u8::try_from((i16::from(c[i]) + step).max(0)).unwrap_or(u8::MAX);
                }
            }
        }
    }
    fn write(&mut self, path: &Path, delete: bool, live: Option<&LiveScene>) -> Result<(), String> {
        let m = self.draft.as_ref().ok_or("No grade selected")?;
        if m.points.len() < 3 && !delete {
            return Err("Place at least three corners.".into());
        }
        let mut next = Grades::load(path)?;
        if let Some(live) = live {
            live.anchor_grades(&mut next)?;
        }
        if self.saved != next {
            return Err("File changed. Cancel and reopen Terrain.".into());
        }
        if let Some(i) = next.modifiers.iter().position(|v| v.id == m.id) {
            if delete {
                next.modifiers.remove(i);
            } else {
                next.modifiers[i] = m.clone();
            }
        } else if !delete {
            next.modifiers.push(m.clone());
        }
        next.save(path)?;
        self.saved = next;
        self.draft = None;
        Ok(())
    }
}

pub(super) struct Panel {
    pub active: bool,
    pub eye: Option<Vec3>,
    enabled: bool,
    previous: bool,
    capture: bool,
    offset: usize,
    drag: Option<usize>,
    confirming: Option<Action>,
    edit: Edit,
    note: String,
    hits: Vec<(Rect, Action)>,
    lines: Vec<ScreenLine>,
    font: WorkspaceFont,
}
fn project(live: &LiveScene, pic: Picture, [x, z]: Point) -> Option<Point> {
    let y = live.survey_height(Vec3::new(x, pic.eye.y, z))?;
    let p = pic.project(Vec3::new(x, y + 0.05, z))?;
    Some([p.x, p.y])
}
fn frame(m: &Modifier, pic: Picture) -> Option<Vec3> {
    let mut min = *m.points.first()?;
    let mut max = min;
    for p in &m.points {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    let span = (pic.width - 386.).max(100.).min(pic.height);
    let h = ((max[0] - min[0]).max(max[1] - min[1]) * 0.68 * pic.height
        / (span * pic.view_tan.max(0.1)))
    .max(10.);
    Some(Vec3::new(
        f32::midpoint(min[0], max[0]) - 386. * h * pic.view_tan / pic.height,
        m.height + h,
        f32::midpoint(min[1], max[1]) + h / genos_scene::PITCH_LIMIT.tan(),
    ))
}

impl Panel {
    pub fn new() -> Self {
        Self {
            active: false,
            eye: None,
            enabled: false,
            previous: false,
            capture: false,
            offset: 0,
            drag: None,
            confirming: None,
            edit: Edit::default(),
            note: String::new(),
            hits: vec![],
            lines: vec![],
            font: WorkspaceFont::new(&genos_ui::desktop_face()),
        }
    }
    pub fn close(&mut self) {
        self.active = false;
        self.edit = Edit::default();
        self.offset = 0;
        self.confirming = None;
        self.note.clear();
        self.hits.clear();
    }
    pub fn open(&mut self, live: &mut LiveScene, pic: Picture) -> Result<(), String> {
        if !self.active {
            if let Err(error) = self.act(Action::Toggle, false, live, pic) {
                self.active = false;
                return Err(error);
            }
        }
        Ok(())
    }

    fn act(
        &mut self,
        a: Action,
        ctrl: bool,
        live: &mut LiveScene,
        pic: Picture,
    ) -> Result<(), String> {
        let Some(path) = live
            .entry()
            .path
            .as_ref()
            .map(|p| p.with_extension("grades.json"))
        else {
            return Ok(());
        };
        self.note.clear();
        match a {
            Action::Block => (),
            Action::Toggle => {
                self.active = !self.active;
                if self.active && self.edit.draft.is_none() {
                    self.edit.saved = Grades::load(&path)?;
                    live.anchor_grades(&mut self.edit.saved)?;
                    if self.offset >= self.edit.saved.modifiers.len() {
                        self.offset = 0;
                    }
                }
            }
            Action::Prev => self.offset = self.offset.saturating_sub(PAGE),
            Action::Next => self.offset += PAGE,
            Action::New => {
                self.edit.picking = false;
                self.edit.create();
            }
            Action::Pad => {
                self.edit.picking = !self.edit.picking;
                if self.edit.picking {
                    self.note = "Click a movable model for its pad.".into();
                }
            }
            Action::Mode => {
                if let Some(m) = self.edit.draft.as_mut() {
                    if m.follow.is_some() {
                        m.follow = None;
                        self.note = "Detached from model.".into();
                    } else if m.surface.is_some() {
                        self.note = "Set grip to auto before offsetting.".into();
                    } else if let Some(&[x, z]) = m.points.first() {
                        m.relative = !m.relative;
                        m.height = if m.relative {
                            0.
                        } else {
                            live.terrain_height(Vec3::new(x, pic.eye.y, z))
                                .unwrap_or(0.)
                        };
                    } else {
                        self.note = "Place a corner first.".into();
                    }
                }
            }
            Action::Surface => {
                use genos_terrain::collision::Surface::{Grass, Pavement, Dirt, Gravel, LooseGravel, Mud, Metal};
                if let Some(m) = self.edit.draft.as_mut() {
                    if m.relative {
                        return Err("Offsets inherit grip.".into());
                    }
                    m.surface = match m.surface {
                        None => Some(Grass),
                        Some(Grass) => Some(Pavement),
                        Some(Pavement) => Some(Dirt),
                        Some(Dirt) => Some(Gravel),
                        Some(Gravel) => Some(LooseGravel),
                        Some(LooseGravel) => Some(Mud),
                        Some(Mud) => Some(Metal),
                        Some(Metal) => None,
                    };
                }
            }
            Action::Select(i) => {
                self.edit.picking = false;
                self.edit.draft = self.edit.saved.modifiers.get(i).cloned();
                self.edit.drawing = false;
            }
            Action::Frame => {
                self.eye = self.edit.draft.as_ref().and_then(|m| {
                    let mut pos = frame(m, pic)?;
                    if m.relative {
                        let [x, z] = m.points[0];
                        pos.y += live.terrain_height(Vec3::new(x, pic.eye.y, z))? - m.height;
                    }
                    Some(pos)
                });
            }
            Action::Change(f, dir) => self.edit.change(f, dir, ctrl),
            Action::Pop => {
                if let Some(m) = &mut self.edit.draft {
                    m.points.pop();
                }
            }
            Action::Tint => {
                if let Some(m) = &mut self.edit.draft {
                    m.color = if m.color.is_some() {
                        None
                    } else {
                        Some([120, 150, 80])
                    };
                }
            }
            Action::Cancel => {
                if self.confirming.take().is_none() {
                    self.edit.draft = None;
                }
            }
            Action::Delete => self.confirming = Some(Action::Confirm),
            Action::Reload => {
                live.reload_grades()?;
                self.edit.saved = Grades::load(&path)?;
                live.anchor_grades(&mut self.edit.saved)?;
                self.offset = 0;
                self.note = "Terrain refreshed.".into();
            }
            Action::Confirm | Action::Save => {
                self.confirming = None;
                self.edit
                    .write(&path, matches!(a, Action::Confirm), Some(live))?;
                if self.offset >= self.edit.saved.modifiers.len() {
                    self.offset = self.offset.saturating_sub(PAGE);
                }
                live.reload_grades()?;
                self.note = "Saved and applied.".into();
            }
        }
        Ok(())
    }
    pub fn update(
        &mut self,
        live: &mut LiveScene,
        p: &mut EditorInput,
        pic: Picture,
        enabled: bool,
    ) {
        self.enabled = enabled;
        self.lines.clear();
        let click = p.buttons[0] && !self.previous;
        self.previous = p.buttons[0];
        if !p.buttons[0] {
            self.drag = None;
            self.capture = false;
        }
        if !enabled {
            return;
        }
        if self.active && p.keys.contains(&EditorKey::Clear) {
            p.keys.retain(|k| *k != EditorKey::Clear);
            if self.confirming.take().is_none() && self.edit.draft.take().is_none() {
                self.active = false;
            }
            self.note.clear();
            return;
        }
        let target = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h)
            .map(|(_, a)| *a);
        if click {
            if let Some(a) = target {
                self.capture = true;
                if let Err(e) = self.act(a, p.ctrl, live, pic) {
                    eprintln!("genos-editor terrain: {e}");
                    self.note = e;
                }
            }
        }
        if self.capture || target.is_some() {
            p.buttons[0] = false;
            p.wheel = 0.;
        }
        if !self.active {
            return;
        }
        if p.y > 60. && self.confirming.is_none() && p.buttons[0] {
            if self.edit.picking && click {
                let ray = pic.ray(Pixel::new(p.x, p.y));
                let scene = live.scene();
                let target = genos_scene::pick::pick_ray(scene, ray.origin, ray.direction).handle;
                if let Some((handle, model)) = scene
                    .models()
                    .find(|(h, m)| Some(*h) == target && m.terrain_child_id().is_some())
                {
                    if let Some(([x, y, z], [u, v, w])) = scene.model_world_bounds(handle) {
                        self.edit.create();
                        self.edit.drawing = false;
                        self.edit.picking = false;
                        if let Some(m) = self.edit.draft.as_mut() {
                            let t = scene.local_transform(handle).translation;
                            m.follow = Some((model.source.clone(), [t.x, t.y, t.z]));
                            m.points = vec![
                                [x - u, z - w],
                                [x + u, z - w],
                                [x + u, z + w],
                                [x - u, z + w],
                            ];
                            m.height = y - v;
                            self.note = "Linked pad. Check the floor height.".into();
                        }
                    }
                } else {
                    self.note = "Pick a movable terrain child.".into();
                }
            } else if self.edit.draft.is_none() && click {
                let ray = pic.ray(Pixel::new(p.x, p.y));
                if let Some(v) = hit(ray, |v| {
                    live.terrain_height(Vec3::new(v.x, ray.origin.y, v.z))
                }) {
                    self.edit.draft = self
                        .edit
                        .saved
                        .modifiers
                        .iter()
                        .filter(|m| m.distance([v.x, v.z]) <= 0.)
                        .max_by_key(|m| m.priority)
                        .cloned();
                    self.edit.drawing = false;
                }
            } else if let Some(m) = &mut self.edit.draft {
                if click {
                    self.drag = m.points.iter().position(|v| {
                        project(live, pic, *v).is_some_and(|[x, y]| (p.x - x).hypot(p.y - y) < 10.)
                    });
                }
                if self.drag.is_some() || click && self.edit.drawing {
                    let ray = pic.ray(Pixel::new(p.x, p.y));
                    if let Some(v) = hit(ray, |v| {
                        live.terrain_height(Vec3::new(v.x, ray.origin.y, v.z))
                    }) {
                        if let Some(i) = self.drag {
                            if i == 0 {
                                m.height = m.plane([v.x, v.z]);
                            }
                            m.points[i] = [v.x, v.z];
                        } else {
                            if m.points.is_empty() {
                                m.height = v.y;
                            }
                            m.points.push([v.x, v.z]);
                            self.drag = Some(m.points.len() - 1);
                        }
                    } else {
                        self.note = "Point outside loaded terrain".into();
                    }
                }
            }
        }
        if p.y > 60. {
            p.buttons[0] = false;
        }
        let selected = self.edit.draft.is_some();
        let grades = self
            .edit
            .draft
            .as_ref()
            .map_or(self.edit.saved.modifiers.as_slice(), std::slice::from_ref);
        for m in grades {
            let color = if selected { MINT } else { [1., 0.78, 0.42] };
            let mut a = m.points.last().and_then(|p| project(live, pic, *p));
            for pt in &m.points {
                let b = project(live, pic, *pt);
                if let (Some(a), Some(b)) = (a, b) {
                    self.lines.push(ScreenLine {
                        a,
                        b,
                        color,
                        width: if selected { 3. } else { 1. },
                    });
                }
                if selected {
                    if let Some([x, y]) = b {
                        self.lines.push(ScreenLine {
                            a: [x - 4., y],
                            b: [x + 4., y],
                            color,
                            width: 8.,
                        });
                    }
                }
                a = b;
            }
        }
    }
    pub fn overlay(&mut self, out: &mut Vec<ScreenRect>, lines: &mut Vec<ScreenLine>) {
        self.hits.clear();
        if !self.enabled {
            return;
        }
        let mut item = |r: Rect, text: &str, action: Option<Action>, active: bool| {
            let color = if active {
                MINT
            } else if action.is_some() {
                [0.2, 0.33, 0.42]
            } else {
                DARK
            };
            self.hits.push((r, action.unwrap_or(Action::Block)));
            out.push(ScreenRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                color,
            });
            let x = r.x + ((r.w - self.font.width(text)) * 0.5).max(5.);
            self.font.paint(
                Rect {
                    x,
                    w: r.w - (x - r.x),
                    ..r
                },
                text,
                if active { DARK } else { [0.94, 0.98, 1.] },
                color,
                |p| {
                    out.push(ScreenRect {
                        x: p.x,
                        y: p.y,
                        w: p.w,
                        h: p.h,
                        color: p.color,
                    });
                },
            );
        };
        if !self.active {
            return;
        }
        // Screen lines composite above the dock. Keep tools and labels readable.
        for line in &self.lines {
            let mut a = line.a;
            let mut b = line.b;
            for (axis, edge) in [(0, 378.), (1, 62.)] {
                if a[axis] > b[axis] {
                    std::mem::swap(&mut a, &mut b);
                }
                if a[axis] < edge && b[axis] >= edge {
                    let t = (edge - a[axis]) / (b[axis] - a[axis]);
                    a[1 - axis] += t * (b[1 - axis] - a[1 - axis]);
                    a[axis] = edge;
                }
            }
            if a[0] >= 378. && b[0] >= 378. && a[1] >= 62. && b[1] >= 62. {
                lines.push(ScreenLine {
                    a,
                    b,
                    color: line.color,
                    width: line.width,
                });
            }
        }
        let row = |x: f32, y: f32, w: f32| Rect {
            x: x + 24.,
            y: 78. + 34. * y,
            w,
            h: 30.,
        };
        item(
            Rect {
                x: 14.,
                y: 68.,
                w: 362.,
                h: 526.,
            },
            "",
            None,
            false,
        );
        if let Some(action) = self.confirming {
            item(
                row(0., 0., 342.),
                "Delete this terrain modifier?",
                None,
                false,
            );
            item(row(0., 2., 162.), "Cancel", Some(Action::Cancel), false);
            item(row(170., 2., 172.), "Delete modifier", Some(action), true);
        } else if let Some(m) = &self.edit.draft {
            item(row(0., 0., 248.), &m.id, None, false);
            item(row(252., 0., 90.), "Frame", Some(Action::Frame), false);
            item(
                row(0., 1., 342.),
                if self.edit.drawing {
                    "Click ground to add corners. Drag to edit."
                } else {
                    "Drag corners to adjust the boundary."
                },
                None,
                false,
            );
            if self.edit.drawing {
                item(row(166., 2., 176.), "Undo corner", Some(Action::Pop), false);
            } else {
                item(
                    row(166., 2., 176.),
                    "Delete...",
                    Some(Action::Delete),
                    false,
                );
            }
            let mut step = |i, label: String, field: Field| {
                item(row(0., i, 254.), &label, None, false);
                item(
                    row(258., i, 40.),
                    "-",
                    Some(Action::Change(field, -1)),
                    false,
                );
                item(
                    row(302., i, 40.),
                    "+",
                    Some(Action::Change(field, 1)),
                    false,
                );
            };
            step(
                3.,
                format!(
                    "{}   {:.3} m",
                    if m.relative {
                        "Offset"
                    } else {
                        "Height at start"
                    },
                    m.height
                ),
                Field::Height,
            );
            step(4., format!("Slope X   {:.1}%", m.slope[0] * 100.), Field::X);
            step(5., format!("Slope Z   {:.1}%", m.slope[1] * 100.), Field::Z);
            step(6., format!("Falloff   {:.2} m", m.falloff), Field::Width);
            step(7., format!("Spacing   {} m", m.spacing), Field::Spacing);
            step(8., format!("Priority   {}", m.priority), Field::Priority);
            if let Some(rgb) = m.color {
                for ((i, v), (y, label)) in
                    rgb.into_iter()
                        .enumerate()
                        .zip([(10., "Red"), (11., "Green"), (12., "Blue")])
                {
                    step(y, format!("{label}   {v}"), Field::Channel(i));
                }
            }
            item(
                row(0., 9., 190.),
                if m.color.is_none() {
                    "Tint ground"
                } else {
                    "Clear tint"
                },
                Some(Action::Tint),
                false,
            );
            item(
                row(194., 9., 148.),
                &format!("Grip: {}", m.surface.map_or("auto", |s| s.as_str())),
                Some(Action::Surface),
                false,
            );
            item(
                row(0., 2., 162.),
                &format!(
                    "{} ({})",
                    if m.follow.is_some() {
                        "Detach"
                    } else if m.relative {
                        "Offset"
                    } else {
                        "Plane"
                    },
                    m.points.len()
                ),
                Some(Action::Mode),
                false,
            );
            item(row(0., 13., 136.), "Cancel", Some(Action::Cancel), false);
            item(
                row(140., 13., 202.),
                "Save modifier",
                Some(Action::Save),
                true,
            );
        } else {
            let all = &self.edit.saved.modifiers;
            item(
                row(0., 0., 342.),
                &format!("Terrain modifiers   /   {}", all.len()),
                None,
                false,
            );
            item(row(0., 1., 180.), "+ Draw polygon", Some(Action::New), true);
            item(
                row(0., 12., 342.),
                "Select a row or click a polygon.",
                None,
                false,
            );
            item(
                row(184., 1., 158.),
                "+ Model pad",
                Some(Action::Pad),
                self.edit.picking,
            );
            let mut y = 2.;
            for (i, m) in all.iter().enumerate().skip(self.offset).take(PAGE) {
                item(row(0., y, 342.), &m.id, Some(Action::Select(i)), false);
                y += 1.;
            }
            if self.offset > 0 {
                item(row(0., 11., 164.), "Previous", Some(Action::Prev), false);
            }
            if self.offset + PAGE < all.len() {
                item(row(170., 11., 172.), "Next", Some(Action::Next), false);
            }
            item(
                row(0., 13., 342.),
                "Refresh terrain",
                Some(Action::Reload),
                false,
            );
        }
        let note = if self.note.is_empty() && self.edit.draft.is_some() {
            "Hold Ctrl for larger steps."
        } else {
            &self.note
        };
        item(row(0., 14., 342.), note, None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_grade_edits_guard_against_stale_deletions() -> Result<(), String> {
        let path = std::env::temp_dir().join(format!("editor-grade-{}.json", std::process::id()));
        let mut edit = Edit::default();
        edit.create();
        edit.draft.as_mut().ok_or("missing draft")?.points = vec![[0., 0.], [10., 0.], [10., 10.]];
        edit.change(Field::Height, 1, true);
        edit.write(&path, false, None)?;
        let saved = Grades::load(&path)?;
        assert!((saved.modifiers[0].height - 0.1).abs() < 0.0001);
        edit.draft = Some(saved.modifiers[0].clone());
        let mut other = saved;
        other.modifiers[0].height = 1.;
        other.save(&path)?;
        assert!(edit.write(&path, true, None).is_err());
        edit.saved = Grades::load(&path)?;
        assert_eq!(edit.saved.modifiers[0].height, 1.);
        edit.draft = Some(edit.saved.modifiers[0].clone());
        edit.write(&path, true, None)?;
        assert!(Grades::load(&path)?.modifiers.is_empty());
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}
