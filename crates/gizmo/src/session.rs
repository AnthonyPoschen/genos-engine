//! The gizmo session: selection, hover, drag, undo, and the agent commands.
//!
//! Edits land on the subjects here. A host copies [`scene_pose_write`] onto
//! the scene with `move_placed` and `Solid.yaw`. The session does not open a
//! socket and does not draw with Vulkan.

use genos_json::{self, Value};
use genos_math::{Quat, Vec3};

use crate::interact::{
    axis_parameter, axis_translation, facing_normal, pick, ray_plane, signed_angle, snap_step, Hit,
};
use crate::model::{Constraint, GizmoDesc, Handle, Mode, ScalarMeasure, SubjectView};
use crate::narrow::{f32_from_f64, f32_from_u32};
use crate::overlay::{self, Overlay};
use crate::picture::{Picture, Pixel};
use crate::settings::GizmoSettings;
use crate::widgets::{
    quat_mul, scene_pose_write, scene_yaw_radians, GizmoSource, PoseGizmo, Registry,
    ScenePoseWrite, VisionGizmo,
};

const HANDLE_CAP: usize = 64;

/// Counters an agent reads from `editor_gizmo_list`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub picks: u32,
    pub misses: u32,
    pub behind: u32,
    pub drags: u32,
    pub commits: u32,
    pub undos: u32,
    pub redos: u32,
    pub stale_rejects: u32,
    pub handles_tested: u32,
    pub primitives: u32,
    pub scale_held: u32,
    pub capped: u32,
}

/// One selected object. `index` and `generation` are a scene handle.
#[derive(Clone, Debug)]
pub struct Subject {
    pub index: u32,
    pub generation: u32,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub components: Vec<String>,
    pub scalars: Vec<(String, f32)>,
}

impl Subject {
    #[must_use]
    pub fn pose(index: u32, generation: u32, translation: Vec3, yaw_radians: f32) -> Self {
        Self {
            index,
            generation,
            translation,
            rotation: Quat::from_axis_angle(Vec3::Y, yaw_radians),
            scale: Vec3::new(1.0, 1.0, 1.0),
            components: vec!["pose".into()],
            scalars: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_vision(mut self, range: f32, angle_deg: f32) -> Self {
        self.components.push("vision".into());
        self.scalars.push(("range".into(), range));
        self.scalars.push(("angle_deg".into(), angle_deg));
        self
    }
}

/// The result of one committed or previewed drag.
#[derive(Clone, Debug)]
pub struct DriveReport {
    pub handle: String,
    pub index: u32,
    pub translation: Vec3,
    pub rotation: Quat,
    pub yaw_radians: f32,
    pub scale: Vec3,
    pub scalar_name: Option<String>,
    pub scalar: Option<f32>,
    pub committed: bool,
}

#[derive(Clone, Debug)]
struct Snapshot {
    index: u32,
    generation: u32,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    scalars: Vec<(String, f32)>,
}

#[derive(Clone, Debug)]
struct Patch {
    before: Vec<Snapshot>,
    after: Vec<Snapshot>,
}

#[derive(Clone, Debug)]
struct ActiveDrag {
    anchor: u32,
    anchor_generation: u32,
    constraint: Constraint,
    plane_normal: Vec3,
    start_s: f32,
    start_hit: Vec3,
    start_planar: Vec3,
    start_screen: f32,
    start_scalar: f32,
    before: Vec<Snapshot>,
}

enum Edit {
    Translate(Vec3),
    Rotate(Quat),
    ScaleAxis { direction: Vec3, factor: f32 },
    ScaleUniform(f32),
    Scalar { name: String, value: f32 },
}

/// Selection, mode, and the undo stack for one editor picture.
pub struct Session {
    registry: Registry,
    subjects: Vec<Subject>,
    selection: Vec<u32>,
    mode: Mode,
    settings: GizmoSettings,
    picture: Picture,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
    hover: Option<(u32, String)>,
    drag: Option<ActiveDrag>,
    stats: Stats,
    /// Planted fault: an axis drag keeps the plane hit instead of the axis.
    axis_free: bool,
}

impl Session {
    #[must_use]
    pub fn standard() -> Self {
        let mut registry = Registry::new();
        registry.register(PoseGizmo);
        registry.register(VisionGizmo);
        Self {
            registry,
            subjects: Vec::new(),
            selection: Vec::new(),
            mode: Mode::Translate,
            settings: GizmoSettings::default(),
            picture: Picture::preset("corner", 320, 180).unwrap_or_else(|| {
                Picture::looking(
                    Vec3::new(4.0, 3.0, 4.0),
                    Vec3::new(-4.0, -3.0, -4.0),
                    320.0,
                    180.0,
                    crate::DEFAULT_VIEW_TAN,
                    0.0,
                )
            }),
            undo: Vec::new(),
            redo: Vec::new(),
            hover: None,
            drag: None,
            stats: Stats::default(),
            axis_free: false,
        }
    }

    pub fn register(&mut self, source: impl GizmoSource + 'static) {
        self.registry.register(source);
    }

    pub fn set_picture(&mut self, picture: Picture) {
        self.picture = picture;
    }

    /// Replace the picture from the agent command's `picture` object.
    ///
    /// # Errors
    ///
    /// The object is not a picture.
    pub fn apply_picture(&mut self, value: &Value) -> Result<(), String> {
        self.picture = picture_from(value)?;
        Ok(())
    }

    #[must_use]
    pub fn picture(&self) -> Picture {
        self.picture
    }

    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.drag = None;
    }

    pub fn cycle_mode(&mut self) {
        self.set_mode(self.mode.cycle());
    }

    #[must_use]
    pub fn settings(&self) -> &GizmoSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut GizmoSettings {
        &mut self.settings
    }

    #[must_use]
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Drop the selection and the subjects, then select every replacement.
    pub fn replace(&mut self, subjects: Vec<Subject>) {
        self.drag = None;
        self.hover = None;
        self.selection = subjects.iter().map(|subject| subject.index).collect();
        self.subjects = subjects;
    }

    /// World point the pointer grabs for one handle on one subject.
    #[must_use]
    pub fn grab(&self, index: u32, name: &str) -> Option<Vec3> {
        self.handle_of(index, name).map(|handle| handle.grab)
    }

    #[must_use]
    pub fn subject(&self, index: u32) -> Option<&Subject> {
        self.subjects.iter().find(|subject| subject.index == index)
    }

    /// The pose a scene writer stores. `None` when `index` is absent.
    #[must_use]
    pub fn scene_pose(&self, index: u32) -> Option<ScenePoseWrite> {
        let subject = self.subject(index)?;
        Some(scene_pose_write(
            subject.translation,
            subject.rotation,
            subject.scale,
        ))
    }

    /// The scene handle's generation no longer matches a drag that was open.
    pub fn invalidate(&mut self, index: u32) {
        if let Some(subject) = self
            .subjects
            .iter_mut()
            .find(|subject| subject.index == index)
        {
            subject.generation = subject.generation.saturating_add(1);
        }
    }

    /// Test seam. An axis drag then keeps the off-axis part of the plane hit.
    pub fn plant_axis_free(&mut self, enabled: bool) {
        self.axis_free = enabled;
    }

    /// Move the pointer. Returns the hovered handle name.
    pub fn hover_at(&mut self, pixel: Pixel) -> Option<String> {
        let hit = self.pick_at(pixel);
        self.hover = hit
            .as_ref()
            .map(|(index, _, hit)| (*index, hit.name.clone()));
        hit.map(|(_, _, hit)| hit.name)
    }

    /// Press on the handle under the pointer.
    ///
    /// # Errors
    ///
    /// Nothing pickable is under the pointer, or the constraint plane misses.
    pub fn begin(&mut self, pixel: Pixel) -> Result<(u32, String), String> {
        let Some((index, generation, hit)) = self.pick_at(pixel) else {
            self.stats.misses = self.stats.misses.saturating_add(1);
            return Err("miss".into());
        };
        self.stats.picks = self.stats.picks.saturating_add(1);
        let constraint = self
            .handle_of(index, &hit.name)
            .ok_or_else(|| format!("missing handle {}", hit.name))?
            .constraint
            .clone();
        let before = self.snapshots_for(&constraint, index);
        let drag = self.arm(index, generation, constraint, pixel, &before)?;
        self.drag = Some(drag);
        self.stats.drags = self.stats.drags.saturating_add(1);
        Ok((index, hit.name))
    }

    /// Move an open drag. Subjects preview the edit. Nothing is committed.
    ///
    /// # Errors
    ///
    /// No drag is open, or the pointer leaves the constraint plane.
    pub fn drag_to(&mut self, pixel: Pixel) -> Result<(), String> {
        let Some(drag) = self.drag.clone() else {
            return Err("no drag".into());
        };
        if self.generation_of(drag.anchor) != Some(drag.anchor_generation) {
            self.reject_stale(&drag);
            return Err("stale scene handle".into());
        }
        self.restore(&drag.before);
        let edit = self.evaluate(&drag, pixel)?;
        self.write_edit(&drag, &edit);
        Ok(())
    }

    /// Commit the open drag as one undo step when a value changed.
    ///
    /// # Errors
    ///
    /// No drag is open, or the scene handle went stale.
    pub fn end(&mut self) -> Result<bool, String> {
        let Some(drag) = self.drag.take() else {
            return Err("no drag".into());
        };
        if self.generation_of(drag.anchor) != Some(drag.anchor_generation) {
            self.reject_stale(&drag);
            return Err("stale scene handle".into());
        }
        let after = self.current_snapshots(&drag.before);
        if snapshots_differ(&drag.before, &after) {
            if after.iter().any(|snap| scale_held(&snap.scale)) {
                self.stats.scale_held = self.stats.scale_held.saturating_add(1);
            }
            self.undo.push(Patch {
                before: drag.before,
                after,
            });
            self.redo.clear();
            self.stats.commits = self.stats.commits.saturating_add(1);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Press, move, and commit one handle on one subject.
    ///
    /// # Errors
    ///
    /// The pointer does not hit `handle` on `index`, or the drag cannot project.
    pub fn drive(
        &mut self,
        index: u32,
        handle: &str,
        from: Pixel,
        to: Pixel,
    ) -> Result<DriveReport, String> {
        let (hit_index, hit_name) = self.begin(from)?;
        if hit_index != index || hit_name != handle {
            self.drag = None;
            return Err(format!(
                "pointer hit {hit_name} on {hit_index}, not {handle} on {index}"
            ));
        }
        self.drag_to(to)?;
        let committed = self.end()?;
        self.report(index, handle, committed)
    }

    /// # Errors
    ///
    /// The undo stack is empty, or a snapshot's generation is stale.
    pub fn undo(&mut self) -> Result<(), String> {
        let Some(patch) = self.undo.pop() else {
            return Err("nothing to undo".into());
        };
        self.apply_snapshots(&patch.before)?;
        self.redo.push(patch);
        self.stats.undos = self.stats.undos.saturating_add(1);
        Ok(())
    }

    /// # Errors
    ///
    /// The redo stack is empty, or a snapshot's generation is stale.
    pub fn redo(&mut self) -> Result<(), String> {
        let Some(patch) = self.redo.pop() else {
            return Err("nothing to redo".into());
        };
        self.apply_snapshots(&patch.after)?;
        self.undo.push(patch);
        self.stats.redos = self.stats.redos.saturating_add(1);
        Ok(())
    }

    #[must_use]
    pub fn overlay(&mut self) -> Overlay {
        let (descs, _) = self.collect();
        let mut primitives = Vec::new();
        for desc in &descs {
            primitives.extend(desc.primitives.clone());
        }
        self.stats.primitives = u32::try_from(primitives.len()).unwrap_or(u32::MAX);
        overlay::tessellate(&primitives, self.picture, !self.settings.xray)
    }

    /// Run one agent command. `name` is the registered command name.
    ///
    /// # Errors
    ///
    /// The name is unknown, or the arguments do not match the command.
    pub fn command(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "editor_gizmo_list" => Ok(self.list_value()),
            "editor_gizmo_select" => {
                self.select_from(args)?;
                Ok(self.list_value())
            }
            "editor_gizmo_mode" => {
                let mode = args.get("mode").and_then(Value::as_str).unwrap_or("cycle");
                if mode == "cycle" {
                    self.cycle_mode();
                } else {
                    let mode = Mode::parse(mode).ok_or_else(|| {
                        format!("mode is translate, rotate, scale, or cycle, got {mode}")
                    })?;
                    self.set_mode(mode);
                }
                Ok(self.list_value())
            }
            "editor_gizmo_drive" => {
                let index = required_u32(args, "index")?;
                let handle = args
                    .get("handle")
                    .and_then(Value::as_str)
                    .ok_or("drive needs handle")?;
                let from = pixel_of(args.get("from").ok_or("drive needs from")?)?;
                let to = pixel_of(args.get("to").ok_or("drive needs to")?)?;
                let report = self.drive(index, handle, from, to)?;
                Ok(report_value(&report, &self.stats))
            }
            "editor_gizmo_undo" => {
                self.undo()?;
                Ok(self.list_value())
            }
            "editor_gizmo_redo" => {
                self.redo()?;
                Ok(self.list_value())
            }
            "editor_gizmo_settings" => {
                self.apply_settings(args)?;
                Ok(self.settings.to_json())
            }
            _ => Err(format!("unknown gizmo command {name}")),
        }
    }

    #[must_use]
    pub fn list_value(&mut self) -> Value {
        let _ = self.collect();
        let selection = self.selection.clone();
        let mut subjects = Vec::new();
        for index in selection {
            let Some(subject) = self
                .subjects
                .iter()
                .find(|item| item.index == index)
                .cloned()
            else {
                continue;
            };
            let pose = scene_pose_write(subject.translation, subject.rotation, subject.scale);
            let descs = self.descs_for(&subject);
            subjects.push(subject_value(&subject, &pose, &descs));
        }
        genos_json::object([
            ("mode", genos_json::string(self.mode.name())),
            ("xray", genos_json::bool(self.settings.xray)),
            ("hover", hover_value(self.hover.as_ref())),
            ("subjects", genos_json::array(subjects)),
            (
                "undo",
                genos_json::int(i64::try_from(self.undo.len()).unwrap_or(i64::MAX)),
            ),
            (
                "redo",
                genos_json::int(i64::try_from(self.redo.len()).unwrap_or(i64::MAX)),
            ),
            ("stats", stats_value(&self.stats)),
        ])
    }

    fn descs_for(&self, subject: &Subject) -> Vec<GizmoDesc> {
        let view = self.view_of(subject);
        self.registry.describe(&view)
    }

    fn select_from(&mut self, args: &Value) -> Result<(), String> {
        if let Some(picture) = args.get("picture") {
            self.picture = picture_from(picture)?;
        }
        let Some(items) = args.get("subjects").and_then(Value::as_array) else {
            return Err("select needs subjects".into());
        };
        let mut subjects = Vec::new();
        for item in items {
            subjects.push(subject_from(item)?);
        }
        self.replace(subjects);
        Ok(())
    }

    fn apply_settings(&mut self, args: &Value) -> Result<(), String> {
        if let Some(text) = args.get("text").and_then(Value::as_str) {
            self.settings.parse(text)?;
            return Ok(());
        }
        let Some(Value::Object(pairs)) = args.get("set").or(Some(args)) else {
            return Ok(());
        };
        for (key, value) in pairs {
            if key == "set" || key == "text" {
                continue;
            }
            let text = match value {
                Value::Bool(on) => {
                    if *on {
                        "on"
                    } else {
                        "off"
                    }
                }
                Value::String(text) => text.as_str(),
                Value::Number(_) => {
                    let number = value
                        .as_f64()
                        .ok_or_else(|| format!("{key} needs a number"))?;
                    let parsed = f32_from_f64(number)?;
                    self.settings.set_key(key, &format!("{parsed}"))?;
                    continue;
                }
                Value::Null | Value::Array(_) | Value::Object(_) => {
                    return Err(format!("{key} needs a number or a string"));
                }
            };
            self.settings.set_key(key, text)?;
        }
        Ok(())
    }

    fn collect(&mut self) -> (Vec<GizmoDesc>, Vec<(u32, u32, Handle)>) {
        let mut descs = Vec::new();
        let mut tagged = Vec::new();
        self.stats.behind = 0;
        for index in self.selection.clone() {
            let Some(subject) = self
                .subjects
                .iter()
                .find(|item| item.index == index)
                .cloned()
            else {
                continue;
            };
            if self.picture.depth(subject.translation) <= 1.0e-4 {
                self.stats.behind = self.stats.behind.saturating_add(1);
                continue;
            }
            let view = self.view_of(&subject);
            for desc in self.registry.describe(&view) {
                for handle in &desc.handles {
                    if tagged.len() >= HANDLE_CAP {
                        self.stats.capped = self.stats.capped.saturating_add(1);
                        break;
                    }
                    tagged.push((subject.index, subject.generation, handle.clone()));
                }
                descs.push(desc);
            }
        }
        (descs, tagged)
    }

    fn view_of<'a>(&'a self, subject: &'a Subject) -> SubjectView<'a> {
        let depth = self.picture.depth(subject.translation).max(0.05);
        let hovered = self.hover.as_ref().and_then(|(index, name)| {
            if *index == subject.index {
                Some(name.as_str())
            } else {
                None
            }
        });
        SubjectView {
            index: subject.index,
            generation: subject.generation,
            translation: subject.translation,
            rotation: subject.rotation,
            scale: subject.scale,
            components: &subject.components,
            scalars: &subject.scalars,
            mode: self.mode,
            hovered,
            world_per_pixel: self.picture.world_per_pixel(depth),
            handle_px: self.settings.handle_px,
        }
    }

    fn pick_at(&mut self, pixel: Pixel) -> Option<(u32, u32, Hit)> {
        let (_, tagged) = self.collect();
        self.stats.handles_tested = self
            .stats
            .handles_tested
            .saturating_add(u32::try_from(tagged.len()).unwrap_or(u32::MAX));
        let mut best: Option<(u32, u32, Hit)> = None;
        let mut cursor = 0;
        while cursor < tagged.len() {
            let index = tagged[cursor].0;
            let mut end = cursor;
            while end < tagged.len() && tagged[end].0 == index {
                end += 1;
            }
            let handles: Vec<Handle> = tagged[cursor..end]
                .iter()
                .map(|(_, _, handle)| handle.clone())
                .collect();
            if let Some(hit) = pick(&handles, self.picture, pixel, self.settings.pick_px) {
                let generation = tagged[cursor].1;
                let replace = match &best {
                    None => true,
                    Some((_, _, current)) => {
                        hit.depth < current.depth - 1.0e-4
                            || ((hit.depth - current.depth).abs() <= 1.0e-4
                                && hit.screen_px < current.screen_px)
                    }
                };
                if replace {
                    best = Some((index, generation, hit));
                }
            }
            cursor = end;
        }
        best
    }

    fn handle_of(&self, index: u32, name: &str) -> Option<Handle> {
        let subject = self.subjects.iter().find(|item| item.index == index)?;
        let view = self.view_of(subject);
        self.registry
            .describe(&view)
            .into_iter()
            .flat_map(|desc| desc.handles)
            .find(|handle| handle.name == name)
    }

    fn arm(
        &self,
        index: u32,
        generation: u32,
        constraint: Constraint,
        pixel: Pixel,
        before: &[Snapshot],
    ) -> Result<ActiveDrag, String> {
        let ray = self.picture.ray(pixel);
        let mut plane_normal = Vec3::Y;
        let mut start_s = 0.0;
        let start_hit;
        let mut start_planar = Vec3::X;
        let mut start_screen = 1.0;
        let mut start_scalar = 0.0;
        match &constraint {
            Constraint::Axis {
                origin, direction, ..
            }
            | Constraint::AxisScale {
                origin, direction, ..
            } => {
                plane_normal = facing_normal(*direction, ray.direction);
                start_hit = ray_plane(ray, *origin, plane_normal).ok_or("axis is edge on")?;
                start_s = axis_parameter(start_hit, *origin, *direction);
            }
            Constraint::Plane { origin, normal, .. } => {
                plane_normal = *normal;
                start_hit = ray_plane(ray, *origin, plane_normal).ok_or("plane is edge on")?;
            }
            Constraint::Ring { origin, axis, .. } => {
                plane_normal = *axis;
                let hit = ray_plane(ray, *origin, *axis).ok_or("ring is edge on")?;
                start_planar = hit - *origin;
                start_hit = hit;
            }
            Constraint::UniformScale { origin } => {
                let projected = self
                    .picture
                    .project(*origin)
                    .ok_or("scale handle is behind the eye")?;
                start_screen = pixel.distance(projected).max(1.0);
                start_hit = *origin;
            }
            Constraint::Scalar {
                name,
                origin,
                direction,
                secondary,
                measure,
            } => {
                start_scalar = self.scalar_of(index, name).unwrap_or(0.0);
                match measure {
                    ScalarMeasure::Along => {
                        plane_normal = facing_normal(*direction, ray.direction);
                        start_hit = ray_plane(ray, *origin, plane_normal)
                            .ok_or("scalar axis is edge on")?;
                        start_s = axis_parameter(start_hit, *origin, *direction);
                    }
                    ScalarMeasure::Angle => {
                        plane_normal = crate::model::unit(direction.cross(*secondary));
                        let hit = ray_plane(ray, *origin, plane_normal)
                            .ok_or("angle plane is edge on")?;
                        start_s = angle_degrees(*direction, hit - *origin);
                        start_hit = hit;
                    }
                }
            }
        }
        Ok(ActiveDrag {
            anchor: index,
            anchor_generation: generation,
            constraint,
            plane_normal,
            start_s,
            start_hit,
            start_planar,
            start_screen,
            start_scalar,
            before: before.to_vec(),
        })
    }

    fn evaluate(&self, drag: &ActiveDrag, pixel: Pixel) -> Result<Edit, String> {
        let ray = self.picture.ray(pixel);
        match &drag.constraint {
            Constraint::Axis {
                origin, direction, ..
            } => {
                let hit = ray_plane(ray, *origin, drag.plane_normal).ok_or("axis is edge on")?;
                let delta = if self.axis_free {
                    hit - drag.start_hit
                } else {
                    let end_s = axis_parameter(hit, *origin, *direction);
                    let delta_s = snap_step(end_s - drag.start_s, self.settings.snap_translation);
                    axis_translation(*direction, 0.0, delta_s)
                };
                Ok(Edit::Translate(delta))
            }
            Constraint::Plane { normal, .. } => {
                let hit = ray_plane(ray, drag.start_hit, *normal).ok_or("plane is edge on")?;
                let mut delta = hit - drag.start_hit;
                delta = delta - *normal * delta.dot(*normal);
                if self.settings.snap_translation > 0.0 {
                    delta.x = snap_step(delta.x, self.settings.snap_translation);
                    delta.y = snap_step(delta.y, self.settings.snap_translation);
                    delta.z = snap_step(delta.z, self.settings.snap_translation);
                    delta = delta - *normal * delta.dot(*normal);
                }
                Ok(Edit::Translate(delta))
            }
            Constraint::Ring { axis, .. } => {
                let hit =
                    ray_plane(ray, drag.constraint.origin(), *axis).ok_or("ring is edge on")?;
                let angle = signed_angle(drag.start_planar, hit - drag.constraint.origin(), *axis);
                let snapped =
                    snap_step(angle.to_degrees(), self.settings.snap_rotation_deg).to_radians();
                Ok(Edit::Rotate(Quat::from_axis_angle(*axis, snapped)))
            }
            Constraint::UniformScale { origin } => {
                let projected = self
                    .picture
                    .project(*origin)
                    .ok_or("scale handle is behind the eye")?;
                let now = pixel.distance(projected).max(0.0);
                let factor = snap_step(
                    (now / drag.start_screen).max(0.01),
                    self.settings.snap_scale,
                );
                Ok(Edit::ScaleUniform(factor))
            }
            Constraint::AxisScale {
                origin, direction, ..
            } => {
                let hit = ray_plane(ray, *origin, drag.plane_normal).ok_or("axis is edge on")?;
                let end_s = axis_parameter(hit, *origin, *direction);
                let factor = if drag.start_s.abs() < 1.0e-4 {
                    1.0
                } else {
                    end_s / drag.start_s
                };
                let factor = snap_step(factor.max(0.01), self.settings.snap_scale);
                Ok(Edit::ScaleAxis {
                    direction: *direction,
                    factor,
                })
            }
            Constraint::Scalar {
                name,
                origin,
                direction,
                measure,
                ..
            } => {
                let value = match measure {
                    ScalarMeasure::Along => {
                        let hit = ray_plane(ray, *origin, drag.plane_normal)
                            .ok_or("scalar axis is edge on")?;
                        let end_s = axis_parameter(hit, *origin, *direction);
                        snap_step(
                            (drag.start_scalar + (end_s - drag.start_s)).max(0.0),
                            self.settings.snap_scalar,
                        )
                    }
                    ScalarMeasure::Angle => {
                        let hit = ray_plane(ray, *origin, drag.plane_normal)
                            .ok_or("angle plane is edge on")?;
                        let measured = angle_degrees(*direction, hit - *origin);
                        let delta = measured - drag.start_s;
                        snap_step(
                            (drag.start_scalar + delta).clamp(1.0, 89.0),
                            self.settings.snap_scalar,
                        )
                    }
                };
                Ok(Edit::Scalar {
                    name: name.clone(),
                    value,
                })
            }
        }
    }

    fn write_edit(&mut self, drag: &ActiveDrag, edit: &Edit) {
        let anchors: Vec<u32> = drag.before.iter().map(|snap| snap.index).collect();
        for index in anchors {
            let Some(before) = drag.before.iter().find(|snap| snap.index == index) else {
                continue;
            };
            let Some(subject) = self.subjects.iter_mut().find(|item| item.index == index) else {
                continue;
            };
            match edit {
                Edit::Translate(delta) => {
                    if subject.components.iter().any(|key| key == "pose") {
                        subject.translation = before.translation + *delta;
                    }
                }
                Edit::Rotate(delta) => {
                    if subject.components.iter().any(|key| key == "pose") {
                        subject.rotation = quat_mul(*delta, before.rotation).normalize();
                    }
                }
                Edit::ScaleUniform(factor) => {
                    if subject.components.iter().any(|key| key == "pose") {
                        subject.scale = before.scale * *factor;
                    }
                }
                Edit::ScaleAxis { direction, factor } => {
                    if subject.components.iter().any(|key| key == "pose") {
                        subject.scale =
                            scale_along(before.scale, before.rotation, *direction, *factor);
                    }
                }
                Edit::Scalar { name, value } => {
                    if let Some(slot) = subject.scalars.iter_mut().find(|(key, _)| key == name) {
                        slot.1 = *value;
                    }
                }
            }
        }
    }

    fn snapshots_for(&self, constraint: &Constraint, anchor: u32) -> Vec<Snapshot> {
        let scalar = match constraint {
            Constraint::Scalar { name, .. } => Some(name.as_str()),
            Constraint::Axis { .. }
            | Constraint::AxisScale { .. }
            | Constraint::Plane { .. }
            | Constraint::Ring { .. }
            | Constraint::UniformScale { .. } => None,
        };
        self.selection
            .iter()
            .filter_map(|index| {
                let subject = self.subjects.iter().find(|item| item.index == *index)?;
                let wanted = if let Some(name) = scalar {
                    subject.scalars.iter().any(|(key, _)| key == name)
                } else {
                    subject.components.iter().any(|key| key == "pose")
                };
                if !wanted && subject.index != anchor {
                    return None;
                }
                Some(snapshot(subject))
            })
            .collect()
    }

    fn current_snapshots(&self, before: &[Snapshot]) -> Vec<Snapshot> {
        before
            .iter()
            .filter_map(|snap| {
                self.subjects
                    .iter()
                    .find(|item| item.index == snap.index)
                    .map(snapshot)
            })
            .collect()
    }

    fn restore(&mut self, snaps: &[Snapshot]) {
        for snap in snaps {
            if let Some(subject) = self
                .subjects
                .iter_mut()
                .find(|item| item.index == snap.index)
            {
                copy_snapshot(subject, snap);
            }
        }
    }

    fn apply_snapshots(&mut self, snaps: &[Snapshot]) -> Result<(), String> {
        for snap in snaps {
            let Some(subject) = self
                .subjects
                .iter_mut()
                .find(|item| item.index == snap.index)
            else {
                self.stats.stale_rejects = self.stats.stale_rejects.saturating_add(1);
                return Err("stale scene handle".into());
            };
            if subject.generation != snap.generation {
                self.stats.stale_rejects = self.stats.stale_rejects.saturating_add(1);
                return Err("stale scene handle".into());
            }
            copy_snapshot(subject, snap);
        }
        Ok(())
    }

    fn reject_stale(&mut self, drag: &ActiveDrag) {
        self.restore(&drag.before);
        self.drag = None;
        self.stats.stale_rejects = self.stats.stale_rejects.saturating_add(1);
    }

    fn generation_of(&self, index: u32) -> Option<u32> {
        self.subjects
            .iter()
            .find(|item| item.index == index)
            .map(|item| item.generation)
    }

    fn scalar_of(&self, index: u32, name: &str) -> Option<f32> {
        self.subjects
            .iter()
            .find(|item| item.index == index)?
            .scalars
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| *value)
    }

    fn report(&self, index: u32, handle: &str, committed: bool) -> Result<DriveReport, String> {
        let subject = self.subject(index).ok_or("missing subject")?;
        let (scalar_name, scalar) = match handle {
            "vision.range" => (
                Some("range".into()),
                subject
                    .scalars
                    .iter()
                    .find(|(key, _)| key == "range")
                    .map(|(_, value)| *value),
            ),
            "vision.angle" => (
                Some("angle_deg".into()),
                subject
                    .scalars
                    .iter()
                    .find(|(key, _)| key == "angle_deg")
                    .map(|(_, value)| *value),
            ),
            _ => (None, None),
        };
        Ok(DriveReport {
            handle: handle.into(),
            index,
            translation: subject.translation,
            rotation: subject.rotation,
            yaw_radians: scene_yaw_radians(subject.rotation),
            scale: subject.scale,
            scalar_name,
            scalar,
            committed,
        })
    }
}

fn snapshot(subject: &Subject) -> Snapshot {
    Snapshot {
        index: subject.index,
        generation: subject.generation,
        translation: subject.translation,
        rotation: subject.rotation,
        scale: subject.scale,
        scalars: subject.scalars.clone(),
    }
}

fn copy_snapshot(subject: &mut Subject, snap: &Snapshot) {
    subject.translation = snap.translation;
    subject.rotation = snap.rotation;
    subject.scale = snap.scale;
    subject.scalars.clone_from(&snap.scalars);
}

fn snapshots_differ(before: &[Snapshot], after: &[Snapshot]) -> bool {
    if before.len() != after.len() {
        return true;
    }
    before.iter().zip(after.iter()).any(|(left, right)| {
        left.translation.x.to_bits() != right.translation.x.to_bits()
            || left.translation.y.to_bits() != right.translation.y.to_bits()
            || left.translation.z.to_bits() != right.translation.z.to_bits()
            || left.rotation.x.to_bits() != right.rotation.x.to_bits()
            || left.rotation.y.to_bits() != right.rotation.y.to_bits()
            || left.rotation.z.to_bits() != right.rotation.z.to_bits()
            || left.rotation.w.to_bits() != right.rotation.w.to_bits()
            || left.scale.x.to_bits() != right.scale.x.to_bits()
            || left.scale.y.to_bits() != right.scale.y.to_bits()
            || left.scale.z.to_bits() != right.scale.z.to_bits()
            || left.scalars != right.scalars
    })
}

fn scale_held(scale: &Vec3) -> bool {
    (scale.x - 1.0).abs() > 1.0e-4
        || (scale.y - 1.0).abs() > 1.0e-4
        || (scale.z - 1.0).abs() > 1.0e-4
}

fn scale_along(scale: Vec3, rotation: Quat, direction: Vec3, factor: f32) -> Vec3 {
    let local = [
        rotation.rotate(Vec3::X).dot(direction).abs(),
        rotation.rotate(Vec3::Y).dot(direction).abs(),
        rotation.rotate(Vec3::Z).dot(direction).abs(),
    ];
    let mut next = scale;
    if local[0] >= local[1] && local[0] >= local[2] {
        next.x *= factor;
    } else if local[1] >= local[2] {
        next.y *= factor;
    } else {
        next.z *= factor;
    }
    next
}

fn angle_degrees(direction: Vec3, toward: Vec3) -> f32 {
    let toward = crate::model::unit(toward);
    let cos = direction.normalize().dot(toward).clamp(-1.0, 1.0);
    cos.acos().to_degrees()
}

fn subject_value(subject: &Subject, pose: &ScenePoseWrite, descs: &[GizmoDesc]) -> Value {
    let gizmos = descs.iter().map(gizmo_value).collect();
    let scalars = subject
        .scalars
        .iter()
        .map(|(name, value)| {
            genos_json::object([
                ("name", genos_json::string(name.clone())),
                ("value", num(*value)),
            ])
        })
        .collect();
    genos_json::object([
        ("index", genos_json::int(i64::from(subject.index))),
        ("generation", genos_json::int(i64::from(subject.generation))),
        ("translation", vec3_value(subject.translation)),
        ("rotation", quat_value(subject.rotation)),
        ("yaw_radians", num(pose.yaw_radians)),
        ("yaw_deg", num(pose.yaw_radians.to_degrees())),
        ("scale", vec3_value(subject.scale)),
        (
            "scene_scale",
            genos_json::string(if pose.scale_held { "held" } else { "unit" }),
        ),
        ("scalars", genos_json::array(scalars)),
        ("gizmos", genos_json::array(gizmos)),
    ])
}

fn gizmo_value(desc: &GizmoDesc) -> Value {
    let handles = desc
        .handles
        .iter()
        .map(|handle| {
            genos_json::object([
                ("name", genos_json::string(handle.name.clone())),
                (
                    "constraint",
                    genos_json::string(handle.constraint.kind_name()),
                ),
            ])
        })
        .collect();
    genos_json::object([
        ("component", genos_json::string(desc.component)),
        ("handles", genos_json::array(handles)),
    ])
}

fn hover_value(hover: Option<&(u32, String)>) -> Value {
    match hover {
        None => Value::Null,
        Some((index, name)) => genos_json::object([
            ("index", genos_json::int(i64::from(*index))),
            ("handle", genos_json::string(name.clone())),
        ]),
    }
}

fn stats_value(stats: &Stats) -> Value {
    genos_json::object([
        ("picks", genos_json::int(i64::from(stats.picks))),
        ("misses", genos_json::int(i64::from(stats.misses))),
        ("behind", genos_json::int(i64::from(stats.behind))),
        ("drags", genos_json::int(i64::from(stats.drags))),
        ("commits", genos_json::int(i64::from(stats.commits))),
        ("undos", genos_json::int(i64::from(stats.undos))),
        ("redos", genos_json::int(i64::from(stats.redos))),
        (
            "stale_rejects",
            genos_json::int(i64::from(stats.stale_rejects)),
        ),
        (
            "handles_tested",
            genos_json::int(i64::from(stats.handles_tested)),
        ),
        ("primitives", genos_json::int(i64::from(stats.primitives))),
        ("scale_held", genos_json::int(i64::from(stats.scale_held))),
        ("capped", genos_json::int(i64::from(stats.capped))),
    ])
}

fn report_value(report: &DriveReport, stats: &Stats) -> Value {
    genos_json::object([
        ("handle", genos_json::string(report.handle.clone())),
        ("index", genos_json::int(i64::from(report.index))),
        ("translation", vec3_value(report.translation)),
        ("rotation", quat_value(report.rotation)),
        ("yaw_radians", num(report.yaw_radians)),
        ("yaw_deg", num(report.yaw_radians.to_degrees())),
        ("scale", vec3_value(report.scale)),
        ("committed", genos_json::bool(report.committed)),
        (
            "scalar",
            match (&report.scalar_name, report.scalar) {
                (Some(name), Some(value)) => genos_json::object([
                    ("name", genos_json::string(name.clone())),
                    ("value", num(value)),
                ]),
                _ => Value::Null,
            },
        ),
        ("stats", stats_value(stats)),
    ])
}

fn vec3_value(value: Vec3) -> Value {
    genos_json::array(vec![num(value.x), num(value.y), num(value.z)])
}

fn quat_value(value: Quat) -> Value {
    genos_json::array(vec![num(value.x), num(value.y), num(value.z), num(value.w)])
}

fn num(value: f32) -> Value {
    genos_json::float(f64::from(value))
}

fn subject_from(value: &Value) -> Result<Subject, String> {
    let index = required_u32(value, "index")?;
    let generation = required_u32(value, "generation")?;
    let translation = vec3_from(
        value
            .get("translation")
            .ok_or("subject needs translation")?,
    )?;
    let rotation = if let Some(rotation) = value.get("rotation") {
        quat_from(rotation)?
    } else if let Some(yaw) = value.get("yaw_deg").and_then(Value::as_f64) {
        let degrees = f32_from_f64(yaw)?;
        Quat::from_axis_angle(Vec3::Y, degrees.to_radians())
    } else {
        Quat::IDENTITY
    };
    let scale = if let Some(scale) = value.get("scale") {
        vec3_from(scale)?
    } else {
        Vec3::new(1.0, 1.0, 1.0)
    };
    let mut components = Vec::new();
    if let Some(items) = value.get("components").and_then(Value::as_array) {
        for item in items {
            components.push(
                item.as_str()
                    .ok_or("component name must be a string")?
                    .to_string(),
            );
        }
    }
    let mut scalars = Vec::new();
    if let Some(Value::Object(pairs)) = value.get("scalars") {
        for (name, item) in pairs {
            let number = item
                .as_f64()
                .ok_or_else(|| format!("scalar {name} needs a number"))?;
            scalars.push((name.clone(), f32_from_f64(number)?));
        }
    }
    Ok(Subject {
        index,
        generation,
        translation,
        rotation,
        scale,
        components,
        scalars,
    })
}

fn picture_from(value: &Value) -> Result<Picture, String> {
    if let Some(name) = value.get("preset").and_then(Value::as_str) {
        let width = optional_u32(value, "width")?.unwrap_or(320);
        let height = optional_u32(value, "height")?.unwrap_or(180);
        return Picture::preset(name, width, height)
            .ok_or_else(|| format!("unknown picture preset {name}"));
    }
    let eye = vec3_from(value.get("eye").ok_or("picture needs eye")?)?;
    let forward = if let Some(target) = value.get("target") {
        vec3_from(target)? - eye
    } else {
        vec3_from(
            value
                .get("forward")
                .ok_or("picture needs target or forward")?,
        )?
    };
    let width = f32_from_u32(optional_u32(value, "width")?.unwrap_or(320));
    let height = f32_from_u32(optional_u32(value, "height")?.unwrap_or(180));
    let view_tan = match value.get("view_tan").and_then(Value::as_f64) {
        Some(value) => f32_from_f64(value)?,
        None => crate::DEFAULT_VIEW_TAN,
    };
    let parallel_half = match value.get("parallel_half").and_then(Value::as_f64) {
        Some(value) => f32_from_f64(value)?,
        None => 0.0,
    };
    Ok(Picture::looking(
        eye,
        forward,
        width,
        height,
        view_tan,
        parallel_half,
    ))
}

fn vec3_from(value: &Value) -> Result<Vec3, String> {
    let items = value.as_array().ok_or("expected [x, y, z]")?;
    if items.len() != 3 {
        return Err("expected [x, y, z]".into());
    }
    Ok(Vec3::new(
        number_of(&items[0])?,
        number_of(&items[1])?,
        number_of(&items[2])?,
    ))
}

fn quat_from(value: &Value) -> Result<Quat, String> {
    let items = value.as_array().ok_or("rotation is [x, y, z, w]")?;
    if items.len() != 4 {
        return Err("rotation is [x, y, z, w]".into());
    }
    Ok(Quat::new(
        number_of(&items[0])?,
        number_of(&items[1])?,
        number_of(&items[2])?,
        number_of(&items[3])?,
    )
    .normalize())
}

fn pixel_of(value: &Value) -> Result<Pixel, String> {
    let items = value.as_array().ok_or("pixel is [x, y]")?;
    if items.len() != 2 {
        return Err("pixel is [x, y]".into());
    }
    Ok(Pixel::new(number_of(&items[0])?, number_of(&items[1])?))
}

fn number_of(value: &Value) -> Result<f32, String> {
    f32_from_f64(value.as_f64().ok_or("expected a number")?)
}

fn required_u32(value: &Value, key: &str) -> Result<u32, String> {
    let number = value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{key} needs an index"))?;
    u32::try_from(number).map_err(|_| format!("{key} does not fit"))
}

fn optional_u32(value: &Value, key: &str) -> Result<Option<u32>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(item) => {
            let number = item
                .as_u64()
                .ok_or_else(|| format!("{key} needs an index"))?;
            u32::try_from(number)
                .map(Some)
                .map_err(|_| format!("{key} does not fit"))
        }
    }
}
