#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::float_cmp,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::redundant_closure_for_method_calls,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::similar_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "TODO(lint-2026-10-14): pre-existing wildcard match. docs/LINT_RULES.md"
)]

//! The scene and camera the frame draws and steps.
//!
//! Edits use stable handles. A collider change rebuilds the room the capsule
//! walks through. The floor handle is always `floor`.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use genos_scene::{
    look_direction, Camera, Light, LocalTransform, Quat, Scene, SceneHandle, Shape, Solid,
    Vec3, Wall, PITCH_LIMIT,
};

use crate::json::{self, Value};

pub const SCENE_URI: &str = "genos://scene";

#[derive(Clone)]
pub struct Host {
    shared: std::sync::Arc<Shared>,
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
}

struct Inner {
    scene: Scene,
    camera: Camera,
    handles: Handles,
    scene_revision: u64,
    published: u64,
    sessions: HashMap<String, bool>,
    /// An edit tool changed the scene since the frame last copied it back.
    dirty: bool,
}

#[derive(Clone)]
struct Handles {
    next: u64,
    walls: Vec<u64>,
    solids: Vec<u64>,
    lights: Vec<u64>,
}

#[derive(Clone, Copy)]
enum Slot {
    Floor,
    Wall(usize),
    Solid(usize),
    Light(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Floor,
    Wall,
    Solid,
    Light,
}

#[derive(Default)]
struct Patch {
    position: Option<Vec3>,
    half_x: Option<f32>,
    half_z: Option<f32>,
    height: Option<f32>,
    size: Option<f32>,
    shape: Option<Shape>,
    color: Option<[f32; 3]>,
    absorption: Option<f32>,
    look: Option<Vec3>,
    yaw: Option<f32>,
    pitch: Option<f32>,
    rotation: Option<Quat>,
    scale: Option<Vec3>,
}

pub enum ToolResult {
    Unknown,
    Done(Result<String, String>),
}

impl Host {
    pub fn new(scene: Scene, camera: Camera) -> Self {
        crate::inspect::publish_scene(&scene, &camera, f64::from(crate::inspect::aspect()));
        let host = Self::detached(scene, camera);
        crate::inspect::bind_host(host.clone());
        host
    }

    pub(crate) fn detached(scene: Scene, camera: Camera) -> Self {
        Self {
            shared: std::sync::Arc::new(Shared {
                inner: Mutex::new(Inner {
                    handles: Handles::index(&scene),
                    scene,
                    camera,
                    scene_revision: 1,
                    published: 0,
                    sessions: HashMap::new(),
                    dirty: false,
                }),
                changed: Condvar::new(),
            }),
        }
    }

    /// The frame's scene and camera replace the copy this host is holding.
    pub fn adopt_drawn(&self, scene: &Scene, camera: &Camera) {
        self.edit(|inner| {
            inner.scene.clone_from(scene);
            inner.camera = camera.clone();
            inner.handles = Handles::index(&inner.scene);
            inner.dirty = false;
        });
    }

    /// Run `body` against the scene this host holds.
    pub fn with_scene<R>(&self, body: impl FnOnce(&mut Scene) -> R) -> R {
        self.edit(|inner| body(&mut inner.scene))
    }

    /// A clone of the scene this host holds.
    #[must_use]
    pub fn scene_clone(&self) -> Scene {
        self.lock().scene.clone()
    }

    /// True once, after an edit tool marked the scene. The flag clears.
    pub fn take_dirty(&self) -> bool {
        self.edit(|inner| {
            let dirty = inner.dirty;
            inner.dirty = false;
            dirty
        })
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.lock().dirty
    }

    pub(crate) fn mark_dirty(&self) {
        self.edit(|inner| inner.dirty = true);
    }

    /// Run one frame against the live scene and camera.
    ///
    /// The closure holds the scene lock. Do not call back into the host.
    /// A change to the scene or the camera pose publishes one resource update.
    pub fn with_frame<R>(&self, body: impl FnOnce(&mut Scene, &mut Camera) -> R) -> R {
        self.edit(move |inner| {
            let scene_before = inner.scene.clone();
            let pose_before = pose(&inner.camera);
            let result = body(&mut inner.scene, &mut inner.camera);
            crate::inspect::publish_scene(
                &inner.scene,
                &inner.camera,
                f64::from(crate::inspect::aspect()),
            );
            let scene_changed = inner.scene != scene_before;
            let pose_changed = pose(&inner.camera) != pose_before;
            if scene_changed {
                inner.scene_revision = inner.scene_revision.wrapping_add(1);
            }
            if scene_changed || pose_changed {
                inner.published = inner.published.wrapping_add(1);
            }
            result
        })
    }

    /// Scene the frame copies into the render world.
    pub fn drawn_scene(&self) -> Scene {
        self.lock().scene.clone()
    }

    pub fn camera(&self) -> Camera {
        self.lock().camera.clone()
    }

    pub fn scene_revision(&self) -> u64 {
        self.lock().scene_revision
    }

    pub(crate) fn open_session(&self) -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = format!(
            "{:x}-{:x}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        self.lock().sessions.insert(id.clone(), false);
        id
    }

    pub(crate) fn close_session(&self, id: &str) {
        self.lock().sessions.remove(id);
    }

    pub(crate) fn session_open(&self, id: &str) -> bool {
        self.lock().sessions.contains_key(id)
    }

    pub(crate) fn published(&self) -> u64 {
        self.lock().published
    }

    pub(crate) fn wake(&self) {
        self.shared.changed.notify_all();
    }

    /// Wait until a subscribed session should hear a resource update.
    /// Returns `None` when `shutdown` is set.
    pub(crate) fn wait_published(
        &self,
        session: &str,
        seen: u64,
        shutdown: &std::sync::atomic::AtomicBool,
    ) -> Option<u64> {
        let mut inner = self.lock();
        loop {
            if shutdown.load(std::sync::atomic::Ordering::SeqCst) {
                return None;
            }
            let subscribed = inner.sessions.get(session).copied().unwrap_or(false);
            if subscribed && inner.published != seen {
                return Some(inner.published);
            }
            let (guard, _) = self
                .shared
                .changed
                .wait_timeout(inner, Duration::from_millis(400))
                .unwrap_or_else(|err| err.into_inner());
            inner = guard;
        }
    }

    pub(crate) fn subscribe(&self, session: &str, uri: &str) -> Result<(), String> {
        if uri != SCENE_URI {
            return Err(format!("unknown resource {uri}"));
        }
        let mut inner = self.lock();
        let Some(flag) = inner.sessions.get_mut(session) else {
            return Err("session is gone".into());
        };
        *flag = true;
        Ok(())
    }

    pub(crate) fn unsubscribe(&self, session: &str, uri: &str) -> Result<(), String> {
        if uri != SCENE_URI {
            return Err(format!("unknown resource {uri}"));
        }
        let mut inner = self.lock();
        let Some(flag) = inner.sessions.get_mut(session) else {
            return Err("session is gone".into());
        };
        *flag = false;
        Ok(())
    }

    pub(crate) fn scene_text(&self) -> String {
        let inner = self.lock();
        json::encode(&document(&inner))
    }

    pub(crate) fn project_copy(&self, camera: Camera) -> Self {
        let inner = self.lock();
        let copy = Self::detached(inner.scene.clone(), camera);
        copy.lock().handles = inner.handles.clone();
        copy
    }

    pub(crate) fn solid_ids(&self) -> (Vec<u64>, u64) {
        let inner = self.lock();
        (inner.handles.solids.clone(), inner.handles.next)
    }

    pub(crate) fn restore_solid_ids(&self, ids: Vec<u64>, next: u64) -> Result<(), String> {
        let mut inner = self.lock();
        if ids.len() != inner.scene.solid_len()
            || ids.iter().any(|id| *id == 0 || *id >= next)
            || ids.windows(2).any(|w| w[0] >= w[1])
            || next == 0
            || next >= i64::MAX.unsigned_abs()
        {
            return Err("invalid recovery handles".into());
        }
        inner.handles.solids = ids;
        inner.handles.next = next;
        Ok(())
    }

    pub(crate) fn apply_project_edit(
        &self,
        name: &str,
        args: &Value,
    ) -> Result<Option<String>, String> {
        let mut inner = self.lock();
        match name {
            "set_camera" => set_camera(&mut inner, args)?,
            "set_object" => set_object(&mut inner, args)?,
            "spawn_object" => return spawn_object(&mut inner, args).map(Some),
            "remove_object" => remove_object(&mut inner, args)?,
            _ => return Err(format!("unknown edit {name}")),
        }
        Ok(None)
    }

    pub(crate) fn project_view(&self, camera: &Camera) -> Value {
        document_at(&self.lock(), camera)
    }

    pub(crate) fn call_tool(&self, name: &str, arguments: &Value) -> ToolResult {
        let known = matches!(
            name,
            "read_scene" | "set_object" | "spawn_object" | "remove_object" | "set_camera"
        );
        if !known {
            return ToolResult::Unknown;
        }
        let outcome = self.edit(|inner| match name {
            "read_scene" => Ok(json::encode(&document(inner))),
            "set_object" => set_object(inner, arguments).map(|()| json::encode(&document(inner))),
            "spawn_object" => spawn_object(inner, arguments).map(|handle| {
                json::encode(&json::object([
                    ("handle", json::string(handle)),
                    ("scene", document(inner)),
                ]))
            }),
            "remove_object" => {
                remove_object(inner, arguments).map(|()| json::encode(&document(inner)))
            }
            "set_camera" => set_camera(inner, arguments).map(|()| json::encode(&document(inner))),
            _ => Err("unknown tool".into()),
        });
        ToolResult::Done(outcome)
    }

    fn edit<R>(&self, body: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = self.lock();
        let before = inner.published;
        let result = body(&mut inner);
        let notify = inner.published != before;
        drop(inner);
        if notify {
            self.shared.changed.notify_all();
        }
        result
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    }
}

impl Handles {
    fn index(scene: &Scene) -> Self {
        let mut handles = Self {
            next: 1,
            walls: Vec::new(),
            solids: Vec::new(),
            lights: Vec::new(),
        };
        for _ in scene.walls() {
            let id = handles.alloc();
            handles.walls.push(id);
        }
        for _ in scene.solids() {
            let id = handles.alloc();
            handles.solids.push(id);
        }
        for _ in scene.lights() {
            let id = handles.alloc();
            handles.lights.push(id);
        }
        handles
    }

    fn alloc(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }
}

fn pose(camera: &Camera) -> (Vec3, u32, u32) {
    (
        camera.position,
        camera.yaw.to_bits(),
        camera.pitch.to_bits(),
    )
}

fn document(inner: &Inner) -> Value {
    document_at(inner, &inner.camera)
}

fn document_at(inner: &Inner, camera: &Camera) -> Value {
    json::object([
        ("floor", floor_value(&inner.scene)),
        (
            "walls",
            json::array(
                inner
                    .scene
                    .walls()
                    .zip(&inner.handles.walls)
                    .enumerate()
                    .map(|(index, (wall, id))| wall_value(&inner.scene, index, *id, wall))
                    .collect(),
            ),
        ),
        (
            "solids",
            json::array(
                inner
                    .scene
                    .solids()
                    .zip(&inner.handles.solids)
                    .enumerate()
                    .map(|(index, (solid, id))| solid_value(&inner.scene, index, *id, solid))
                    .collect(),
            ),
        ),
        (
            "lights",
            json::array(
                inner
                    .scene
                    .lights()
                    .zip(&inner.handles.lights)
                    .enumerate()
                    .map(|(index, (light, id))| light_value(&inner.scene, index, *id, light))
                    .collect(),
            ),
        ),
        ("camera", camera_value(camera)),
    ])
}

pub(crate) fn camera_value(camera: &Camera) -> Value {
    json::object([
        ("position", vec3_value(camera.position)),
        ("yaw", json::float(f64::from(camera.yaw))),
        ("pitch", json::float(f64::from(camera.pitch))),
        ("look", vec3_value(look_direction(camera.yaw, camera.pitch))),
    ])
}

fn floor_value(scene: &Scene) -> Value {
    let floor = &scene.floor;
    let pose = scene.local_transform(scene.floor_handle());
    json::object([
        ("handle", json::string("floor")),
        ("position", vec3_value(floor.position)),
        ("rotation", quat_value(pose.rotation)),
        ("scale", vec3_value(pose.scale)),
        ("half_x", json::float(floor.half_x as f64)),
        ("half_z", json::float(floor.half_z as f64)),
        ("color", color_value(floor.color)),
    ])
}

fn wall_value(scene: &Scene, index: usize, id: u64, wall: &Wall) -> Value {
    let pose = pose_of(scene, scene.wall_handle(index));
    json::object([
        ("handle", json::string(format!("wall:{id}"))),
        ("position", vec3_value(wall.position)),
        ("rotation", quat_value(pose.rotation)),
        ("scale", vec3_value(pose.scale)),
        ("half_x", json::float(wall.half_x as f64)),
        ("half_z", json::float(wall.half_z as f64)),
        ("height", json::float(wall.height as f64)),
        ("color", color_value(wall.color)),
        ("absorption", json::float(wall.absorption as f64)),
    ])
}

fn solid_value(scene: &Scene, index: usize, id: u64, solid: &Solid) -> Value {
    let pose = pose_of(scene, scene.solid_handle(index));
    json::object([
        ("handle", json::string(format!("solid:{id}"))),
        ("shape", json::string(shape_name(solid.shape))),
        ("position", vec3_value(solid.position)),
        ("rotation", quat_value(pose.rotation)),
        ("scale", vec3_value(pose.scale)),
        ("size", json::float(solid.size as f64)),
        ("height", json::float(solid.height as f64)),
        ("color", color_value(solid.color)),
        ("absorption", json::float(solid.absorption as f64)),
    ])
}

fn light_value(scene: &Scene, index: usize, id: u64, light: &Light) -> Value {
    let pose = pose_of(scene, scene.light_handle(index));
    json::object([
        ("handle", json::string(format!("light:{id}"))),
        ("position", vec3_value(light.position)),
        ("rotation", quat_value(pose.rotation)),
        ("scale", vec3_value(pose.scale)),
        ("color", color_value(light.color)),
    ])
}

fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Square => "square",
        Shape::Circle => "circle",
    }
}

fn pose_of(scene: &Scene, handle: Option<genos_scene::SceneHandle>) -> LocalTransform {
    handle.map_or_else(LocalTransform::identity, |handle| {
        scene.local_transform(handle)
    })
}

fn quat_value(value: Quat) -> Value {
    json::array(vec![
        json::float(value.x as f64),
        json::float(value.y as f64),
        json::float(value.z as f64),
        json::float(value.w as f64),
    ])
}

fn vec3_value(value: Vec3) -> Value {
    json::array(vec![
        json::float(value.x as f64),
        json::float(value.y as f64),
        json::float(value.z as f64),
    ])
}

fn color_value(color: [f32; 3]) -> Value {
    json::array(vec![
        json::float(color[0] as f64),
        json::float(color[1] as f64),
        json::float(color[2] as f64),
    ])
}

fn set_object(inner: &mut Inner, arguments: &Value) -> Result<(), String> {
    let handle = required_str(arguments, "handle")?;
    let patch = parse_patch(&without(arguments, &["handle"])?)?;
    let slot = find(inner, handle).ok_or_else(|| format!("unknown handle {handle}"))?;
    reject_unused(slot.kind(), &patch)?;
    let object = scene_handle(inner, slot).ok_or_else(|| format!("unknown handle {handle}"))?;
    if let Slot::Solid(index) = slot {
        if patch.position.is_some()
            || patch.shape.is_some()
            || patch.size.is_some()
            || patch.height.is_some()
        {
            inner.camera.release_codimation(index);
        }
    }
    let mut touch = Touch { changed: false, geometry: false };
    write_patch(&mut inner.scene, object, slot, &patch, &mut touch)?;
    if !touch.changed {
        return Ok(());
    }
    if touch.geometry {
        inner.camera.attach_scene(&inner.scene);
    }
    touch_scene(inner);
    Ok(())
}

fn scene_handle(inner: &Inner, slot: Slot) -> Option<SceneHandle> {
    match slot {
        Slot::Floor => Some(inner.scene.floor_handle()),
        Slot::Wall(index) => inner.scene.wall_handle(index),
        Slot::Solid(index) => inner.scene.solid_handle(index),
        Slot::Light(index) => inner.scene.light_handle(index),
    }
}

struct Touch {
    changed: bool,
    geometry: bool,
}

fn write_patch(
    scene: &mut Scene,
    handle: SceneHandle,
    slot: Slot,
    patch: &Patch,
    touch: &mut Touch,
) -> Result<(), String> {
    if let Some(position) = patch.position {
        let across = !matches!(slot, Slot::Light(_));
        let vertical = matches!(slot, Slot::Solid(_));
        write_one(scene, handle, "x", &format!("{}", position.x), across, touch)?;
        write_one(scene, handle, "y", &format!("{}", position.y), vertical, touch)?;
        write_one(scene, handle, "z", &format!("{}", position.z), across, touch)?;
    }
    if let Some(value) = patch.half_x {
        write_one(scene, handle, "half_x", &format!("{value}"), true, touch)?;
    }
    if let Some(value) = patch.half_z {
        write_one(scene, handle, "half_z", &format!("{value}"), true, touch)?;
    }
    if let Some(value) = patch.height {
        write_one(scene, handle, "height", &format!("{value}"), true, touch)?;
    }
    if let Some(value) = patch.size {
        write_one(scene, handle, "size", &format!("{value}"), true, touch)?;
    }
    if let Some(shape) = patch.shape {
        let name = match shape {
            Shape::Square => "square",
            Shape::Circle => "circle",
        };
        write_one(scene, handle, "shape", name, true, touch)?;
    }
    if let Some([red, green, blue]) = patch.color {
        let text = format!("{red} {green} {blue}");
        write_one(scene, handle, "color", &text, false, touch)?;
    }
    if let Some(value) = patch.absorption {
        write_one(scene, handle, "absorption", &format!("{value}"), false, touch)?;
    }
    if let Some(rotation) = patch.rotation {
        let text = format!(
            "{} {} {} {}",
            rotation.x, rotation.y, rotation.z, rotation.w
        );
        write_one(scene, handle, "rotation", &text, true, touch)?;
    }
    if let Some(scale) = patch.scale {
        let text = format!("{} {} {}", scale.x, scale.y, scale.z);
        write_one(scene, handle, "scale", &text, true, touch)?;
    }
    Ok(())
}

fn write_one(
    scene: &mut Scene,
    handle: SceneHandle,
    field: &str,
    value: &str,
    counts_geometry: bool,
    touch: &mut Touch,
) -> Result<(), String> {
    match scene.set_field(handle, field, value) {
        Ok(true) => {
            touch.changed = true;
            if counts_geometry {
                touch.geometry = true;
            }
            Ok(())
        }
        Ok(false) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn apply_pose_handle(scene: &mut Scene, handle: SceneHandle, patch: &Patch) {
    if let Some(position) = patch.position {
        let _ = scene.move_object(handle, position.x, position.y, position.z);
    }
    if let Some(rotation) = patch.rotation {
        let _ = scene.set_rotation(handle, rotation);
    }
    if let Some(scale) = patch.scale {
        let _ = scene.set_scale(handle, scale);
    }
}

fn spawn_object(inner: &mut Inner, arguments: &Value) -> Result<String, String> {
    let kind = required_str(arguments, "kind")?;
    let patch = parse_patch(&without(arguments, &["kind"])?)?;
    let handle = match kind {
        "wall" => {
            reject_unused(Kind::Wall, &patch)?;
            let mut wall = Wall {
                base: 0.0,
                position: Vec3::ZERO,
                half_x: 0.5,
                half_z: 0.5,
                height: 2.6,
                color: [1.0, 1.0, 1.0],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            };
            apply_wall(&mut wall, &patch);
            let id = inner.handles.alloc();
            inner.scene.push_wall(wall);
            if let Some(index) = inner.scene.wall_len().checked_sub(1) {
                if let Some(handle) = inner.scene.wall_handle(index) {
                    apply_pose_handle(&mut inner.scene, handle, &patch);
                }
            }
            inner.handles.walls.push(id);
            inner.camera.attach_scene(&inner.scene);
            format!("wall:{id}")
        }
        "solid" => {
            reject_unused(Kind::Solid, &patch)?;
            let mut solid = Solid {
                shape: Shape::Square,
                position: Vec3::ZERO,
                size: 1.0,
                height: 1.2,
                color: [1.0, 1.0, 1.0],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            };
            apply_solid(&mut solid, &patch);
            let id = inner.handles.alloc();
            inner.scene.push_solid(solid);
            if let Some(index) = inner.scene.solid_len().checked_sub(1) {
                if let Some(handle) = inner.scene.solid_handle(index) {
                    apply_pose_handle(&mut inner.scene, handle, &patch);
                }
            }
            inner.handles.solids.push(id);
            inner.camera.attach_scene(&inner.scene);
            format!("solid:{id}")
        }
        "light" => {
            reject_unused(Kind::Light, &patch)?;
            let mut light = Light {
                position: Vec3::new(0.0, 2.0, 0.0),
                color: [1.0, 1.0, 1.0],

                direction: Vec3::ZERO,
            };
            apply_light(&mut light, &patch);
            let id = inner.handles.alloc();
            inner.scene.push_light(light);
            if let Some(index) = inner.scene.light_len().checked_sub(1) {
                if let Some(handle) = inner.scene.light_handle(index) {
                    apply_pose_handle(&mut inner.scene, handle, &patch);
                }
            }
            inner.handles.lights.push(id);
            format!("light:{id}")
        }
        _ => return Err("kind must be wall, solid, or light".into()),
    };
    touch_scene(inner);
    Ok(handle)
}

fn remove_object(inner: &mut Inner, arguments: &Value) -> Result<(), String> {
    require_only(arguments, "handle")?;
    let handle = required_str(arguments, "handle")?;
    let slot = find(inner, handle).ok_or_else(|| format!("unknown handle {handle}"))?;
    match slot {
        Slot::Floor => return Err("the floor stays".into()),
        Slot::Wall(index) => {
            inner.scene.remove_wall(index);
            inner.handles.walls.remove(index);
        }
        Slot::Solid(index) => {
            inner.camera.solid_removed(index);
            inner.scene.remove_solid(index);
            inner.handles.solids.remove(index);
        }
        Slot::Light(index) => {
            inner.scene.remove_light(index);
            inner.handles.lights.remove(index);
        }
    }
    if !matches!(slot, Slot::Light(_)) {
        inner.camera.attach_scene(&inner.scene);
    }
    touch_scene(inner);
    Ok(())
}

fn set_camera(inner: &mut Inner, arguments: &Value) -> Result<(), String> {
    let patch = parse_patch(arguments)?;
    reject_camera_only(&patch)?;
    let mut position = inner.camera.position;
    let mut yaw = inner.camera.yaw;
    let mut pitch = inner.camera.pitch;
    if let Some(look) = patch.look {
        let (next_yaw, next_pitch) = yaw_pitch(look);
        yaw = next_yaw;
        pitch = next_pitch;
    }
    if let Some(value) = patch.yaw {
        yaw = value;
    }
    if let Some(value) = patch.pitch {
        pitch = value;
    }
    if let Some(value) = patch.position {
        position = value;
    }
    pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    if position == inner.camera.position && yaw == inner.camera.yaw && pitch == inner.camera.pitch {
        return Ok(());
    }
    inner.camera.set_pose(position, yaw, pitch);
    inner.published = inner.published.wrapping_add(1);
    Ok(())
}

fn touch_scene(inner: &mut Inner) {
    inner.scene_revision = inner.scene_revision.wrapping_add(1);
    inner.published = inner.published.wrapping_add(1);
}

fn yaw_pitch(look: Vec3) -> (f32, f32) {
    let length = look.length();
    if length < 1.0e-8 {
        return (0.0, 0.0);
    }
    let dir = look / length;
    let pitch = dir.y.clamp(-1.0, 1.0).asin();
    let yaw = dir.x.atan2(-dir.z);
    (yaw, pitch)
}

fn find(inner: &Inner, handle: &str) -> Option<Slot> {
    if handle == "floor" {
        return Some(Slot::Floor);
    }
    let (kind, id) = handle.split_once(':')?;
    let id: u64 = id.parse().ok()?;
    match kind {
        "wall" => inner
            .handles
            .walls
            .iter()
            .position(|item| *item == id)
            .map(Slot::Wall),
        "solid" => inner
            .handles
            .solids
            .iter()
            .position(|item| *item == id)
            .map(Slot::Solid),
        "light" => inner
            .handles
            .lights
            .iter()
            .position(|item| *item == id)
            .map(Slot::Light),
        _ => None,
    }
}

impl Slot {
    fn kind(self) -> Kind {
        match self {
            Slot::Floor => Kind::Floor,
            Slot::Wall(_) => Kind::Wall,
            Slot::Solid(_) => Kind::Solid,
            Slot::Light(_) => Kind::Light,
        }
    }
}

fn apply_wall(wall: &mut Wall, patch: &Patch) {
    if let Some(position) = patch.position {
        wall.position = position;
    }
    if let Some(half_x) = patch.half_x {
        wall.half_x = half_x;
    }
    if let Some(half_z) = patch.half_z {
        wall.half_z = half_z;
    }
    if let Some(height) = patch.height {
        wall.height = height;
    }
    if let Some(color) = patch.color {
        wall.color = color;
    }
    if let Some(absorption) = patch.absorption {
        wall.absorption = absorption;
    }
}

fn apply_solid(solid: &mut Solid, patch: &Patch) {
    if let Some(position) = patch.position {
        solid.position = position;
    }
    if let Some(size) = patch.size {
        solid.size = size;
    }
    if let Some(height) = patch.height {
        solid.height = height;
    }
    if let Some(shape) = patch.shape {
        solid.shape = shape;
    }
    if let Some(color) = patch.color {
        solid.color = color;
    }
    if let Some(absorption) = patch.absorption {
        solid.absorption = absorption;
    }
}

fn apply_light(light: &mut Light, patch: &Patch) {
    if let Some(position) = patch.position {
        light.position = position;
    }
    if let Some(color) = patch.color {
        light.color = color;
    }
}

fn reject_unused(kind: Kind, patch: &Patch) -> Result<(), String> {
    let mut bad = Vec::new();
    let (half, height, size, shape, absorption, pose) = match kind {
        Kind::Floor => (true, false, false, false, false, false),
        Kind::Wall => (true, true, false, false, true, false),
        Kind::Solid => (false, true, true, true, true, false),
        Kind::Light => (false, false, false, false, false, false),
    };
    if !half && (patch.half_x.is_some() || patch.half_z.is_some()) {
        bad.push("half_x");
    }
    if !height && patch.height.is_some() {
        bad.push("height");
    }
    if !size && patch.size.is_some() {
        bad.push("size");
    }
    if !shape && patch.shape.is_some() {
        bad.push("shape");
    }
    if !absorption && patch.absorption.is_some() {
        bad.push("absorption");
    }
    if !pose && (patch.yaw.is_some() || patch.pitch.is_some() || patch.look.is_some()) {
        bad.push("yaw");
    }
    if kind == Kind::Light && (patch.half_x.is_some() || patch.half_z.is_some()) {
        // already recorded
    }
    if !bad.is_empty() {
        return Err(format!("this object has no {}", bad.join(" ")));
    }
    Ok(())
}

fn reject_camera_only(patch: &Patch) -> Result<(), String> {
    if patch.half_x.is_some()
        || patch.half_z.is_some()
        || patch.height.is_some()
        || patch.size.is_some()
        || patch.shape.is_some()
        || patch.color.is_some()
        || patch.absorption.is_some()
        || patch.rotation.is_some()
        || patch.scale.is_some()
    {
        return Err("set_camera takes position, yaw, pitch, or look".into());
    }
    Ok(())
}

fn parse_patch(value: &Value) -> Result<Patch, String> {
    let Some(pairs) = value.as_object_pairs() else {
        return Err("arguments must be an object".into());
    };
    let mut patch = Patch::default();
    for (key, item) in pairs {
        match key.as_str() {
            "position" => patch.position = Some(parse_vec3(item)?),
            "look" => patch.look = Some(parse_vec3(item)?),
            "half_x" => patch.half_x = Some(parse_non_negative(item, "half_x")?),
            "half_z" => patch.half_z = Some(parse_non_negative(item, "half_z")?),
            "height" => patch.height = Some(parse_non_negative(item, "height")?),
            "size" => patch.size = Some(parse_non_negative(item, "size")?),
            "yaw" => patch.yaw = Some(parse_finite(item, "yaw")?),
            "pitch" => patch.pitch = Some(parse_finite(item, "pitch")?),
            "absorption" => patch.absorption = Some(parse_finite(item, "absorption")?),
            "shape" => {
                let name = item.as_str().ok_or("shape must be a string")?;
                patch.shape = Some(match name {
                    "square" => Shape::Square,
                    "circle" => Shape::Circle,
                    _ => return Err("shape must be square or circle".into()),
                });
            }
            "color" => patch.color = Some(parse_color(item)?),
            "rotation" => patch.rotation = Some(parse_quat(item)?),
            "scale" => patch.scale = Some(parse_vec3(item)?),
            other => return Err(format!("unknown field {other}")),
        }
    }
    Ok(patch)
}

fn parse_quat(value: &Value) -> Result<Quat, String> {
    let Some(items) = value.as_array() else {
        return Err("rotation must be four numbers".into());
    };
    if items.len() != 4 {
        return Err("rotation must be four numbers".into());
    }
    Ok(Quat::new(
        parse_finite(&items[0], "x")?,
        parse_finite(&items[1], "y")?,
        parse_finite(&items[2], "z")?,
        parse_finite(&items[3], "w")?,
    ))
}

fn parse_vec3(value: &Value) -> Result<Vec3, String> {
    let Some(items) = value.as_array() else {
        return Err("position must be three numbers".into());
    };
    if items.len() != 3 {
        return Err("position must be three numbers".into());
    }
    Ok(Vec3::new(
        parse_finite(&items[0], "x")?,
        parse_finite(&items[1], "y")?,
        parse_finite(&items[2], "z")?,
    ))
}

fn parse_color(value: &Value) -> Result<[f32; 3], String> {
    let Some(items) = value.as_array() else {
        return Err("color must be three numbers".into());
    };
    if items.len() != 3 {
        return Err("color must be three numbers".into());
    }
    Ok([
        parse_finite(&items[0], "color")?,
        parse_finite(&items[1], "color")?,
        parse_finite(&items[2], "color")?,
    ])
}

fn parse_finite(value: &Value, name: &str) -> Result<f32, String> {
    let number = value
        .as_f64()
        .ok_or_else(|| format!("{name} must be a number"))? as f32;
    if !number.is_finite() {
        return Err(format!("{name} must be a finite number"));
    }
    Ok(number)
}

fn parse_non_negative(value: &Value, name: &str) -> Result<f32, String> {
    let number = parse_finite(value, name)?;
    if number < 0.0 {
        return Err(format!("{name} must be zero or greater"));
    }
    Ok(number)
}

fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {key}"))
}

fn without(value: &Value, skip: &[&str]) -> Result<Value, String> {
    let Some(pairs) = value.as_object_pairs() else {
        return Err("arguments must be an object".into());
    };
    let mut kept = Vec::new();
    for (key, item) in pairs {
        if skip.contains(&key.as_str()) {
            continue;
        }
        kept.push((key.clone(), item.clone()));
    }
    Ok(Value::Object(kept))
}

fn require_only(value: &Value, key: &str) -> Result<(), String> {
    let Some(pairs) = value.as_object_pairs() else {
        return Err("arguments must be an object".into());
    };
    for (name, _) in pairs {
        if name != key {
            return Err(format!("unknown field {name}"));
        }
    }
    Ok(())
}

trait ObjectPairs {
    fn as_object_pairs(&self) -> Option<&[(String, Value)]>;
}

impl ObjectPairs for Value {
    fn as_object_pairs(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(pairs) => Some(pairs),
            _ => None,
        }
    }
}
