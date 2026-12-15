//! Entity, asset and picture catalogue for an agent on the MCP port.
//!
//! The frame publishes the camera the frustum test uses. Entity rows are the
//! bound host scene. `set_transform`, `set_material`, `spawn`, `delete`, and
//! `undo` write that scene and the scene file.
//!
//! The record is `docs/systems/editor/agent-inspection.md`.

use std::path::Path;
use std::sync::Mutex;

use genos_load::{
    decode_geometry, decode_images, load_gltf_file, load_image, load_material, load_mesh, Clip,
    CookedGeometry, FileSource, GltfScene, PbrMaterial, Skin, TextureSlot,
};
use genos_ecs::SceneHandle;
use genos_scene::{
    view_proj, Camera, Model, ModelClip, ModelJoint, ModelMaterial, ModelSlot, Parent, Quat, Scene,
    Shape, Solid, Vec3, Wall,
};

use crate::command::CommandSpec;
use crate::json::{self, Value};

/// Sides of a round solid. Matches `genos_render::scene_mesh::CIRCLE_SEGMENTS`.
const CIRCLE_SEGMENTS: u64 = 64;

struct Store {
    preview: bool,
    camera: Option<Camera>,
    aspect: f32,
    file: Option<std::path::PathBuf>,
    host: Option<crate::live::Host>,
    pending_mesh: Option<MeshInspection>,
}

struct Record {
    id: String,
    name: String,
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    components: Vec<String>,
    parent: Option<String>,
    asset: Option<String>,
    center: [f32; 3],
    half: [f32; 3],
    detail: Detail,
}

struct Detail {
    meshes: Vec<MeshInfo>,
    materials: Vec<MaterialInfo>,
    clips: Vec<ClipInfo>,
    skeleton: Option<SkeletonInfo>,
    analytic: Option<Analytic>,
}

struct MeshInfo {
    name: String,
    vertices: u64,
    submeshes: u64,
    triangles: u64,
    source: &'static str,
}

struct MaterialInfo {
    name: String,
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    slots: Vec<SlotInfo>,
}

struct SlotInfo {
    slot: &'static str,
    path: Option<String>,
    texcoord: u32,
    image: Option<u64>,
}

#[derive(Clone)]
struct ClipInfo {
    name: String,
    duration: f32,
    skin: Option<u64>,
}

#[derive(Clone)]
struct SkeletonInfo {
    name: String,
    joints: Vec<JointInfo>,
}

#[derive(Clone)]
struct JointInfo {
    name: String,
    parent: Option<u32>,
}

struct Analytic {
    kind: &'static str,
    shape: Option<&'static str>,
    size: Option<[f32; 3]>,
    color: [f32; 3],
}

static STORE: Mutex<Store> = Mutex::new(Store {
    preview: false,
    camera: None,
    aspect: 16.0 / 9.0,
    file: None,
    host: None,
    pending_mesh: None,
});

fn lock() -> std::sync::MutexGuard<'static, Store> {
    STORE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The picture aspect last published, or 16/9 before the first picture.
#[must_use]
pub fn aspect() -> f32 {
    lock().aspect
}

/// Remember the host whose scene the catalogue reads. `Host::new` calls this.
pub fn bind_host(host: crate::live::Host) {
    let mut store = lock();
    store.host = Some(host);
    store.preview = false;
}

/// Block writes of the viewed scene while its published values include an uncommitted preview.
pub fn set_editor_preview(active: bool) {
    lock().preview = active;
}

fn check_writable(target: &crate::open_scenes::Target) -> Result<(), String> {
    if *target == crate::open_scenes::Target::Viewed && lock().preview {
        return Err("keep or discard the editor preview before editing this scene".into());
    }
    Ok(())
}

/// The scene file an edit writes its saved objects into. `None` writes
/// `./genos-debug/scene/scene.scene`, which then holds only those lines.
pub fn set_scene_file(path: impl Into<std::path::PathBuf>) {
    lock().file = Some(path.into());
}

/// Replace the camera the frustum test uses. The entities are the host's scene.
///
/// `aspect` is width divided by height. A finite positive value is stored for
/// the view matrix. Anything else leaves the previous aspect in place.
pub fn publish_scene(_scene: &Scene, camera: &Camera, aspect: f64) {
    let mut store = lock();
    store.camera = Some(camera.clone());
    if let Some(narrowed) = narrow_aspect(aspect) {
        store.aspect = narrowed;
    }
}

/// Drop model rows on the host scene. Placed floor, walls, solids, and lights stay.
pub fn clear_attached() {
    let Some(host) = lock().host.clone() else {
        return;
    };
    host.with_scene(|scene| {
        let handles: Vec<_> = scene.models().map(|(handle, _)| handle).collect();
        for handle in handles {
            let _ = scene.despawn_model(handle);
        }
    });
}

/// Spawn one glTF file's instances as scene-store rows on `scene`.
pub fn attach_gltf(scene: &mut Scene, path: &Path, loaded: &GltfScene) {
    let models = gltf_models(path, loaded);
    sync_models(scene, &path.display().to_string(), models);
}

/// Publish one glTF file onto the bound host scene.
pub fn publish_gltf(path: &Path, loaded: &GltfScene) {
    let Some(host) = lock().host.clone() else {
        return;
    };
    host.with_scene(|scene| attach_gltf(scene, path, loaded));
}

/// One mesh-workbench object, in mesh space. `lift` is applied by [`publish_mesh`].
#[derive(Clone, Debug)]
pub struct MeshPartInspection {
    /// mesh-workbench object id.
    pub object: u64,
    pub name: String,
    pub vertices: u64,
    pub triangles: u64,
    pub submeshes: u64,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub texture_names: Vec<String>,
    pub texture_paths: Vec<Option<String>>,
}

/// A texture image the workspace holds. There is no file path.
#[derive(Clone, Debug)]
pub struct MeshTextureInspection {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub path: Option<String>,
}

/// One bone. `parent` is the parent's name, when it has one.
#[derive(Clone, Debug)]
pub struct MeshBoneInspection {
    pub name: String,
    pub parent: Option<String>,
}

/// One clip on the workspace rig.
#[derive(Clone, Debug)]
pub struct MeshClipInspection {
    pub name: String,
    pub duration: f32,
}

/// The open mesh workspace.
#[derive(Clone, Debug)]
pub struct MeshInspection {
    pub dir: String,
    pub revision: u64,
    /// Metres added to Y so the mesh stands on the ground.
    pub lift: f32,
    pub parts: Vec<MeshPartInspection>,
    pub textures: Vec<MeshTextureInspection>,
    pub bones: Vec<MeshBoneInspection>,
    pub clips: Vec<MeshClipInspection>,
}

/// Spawn one mesh workspace as scene-store rows on `scene`.
pub fn attach_mesh(scene: &mut Scene, mesh: &MeshInspection) {
    sync_models(scene, &mesh.dir, mesh_models(mesh));
}

/// Publish a mesh workspace onto the bound host scene.
pub fn publish_mesh(mesh: &MeshInspection) {
    let host = {
        let mut store = lock();
        store.pending_mesh = Some(mesh.clone());
        store.host.clone()
    };
    if let Some(host) = host {
        host.with_scene(|scene| attach_mesh(scene, mesh));
    }
}

/// The four catalogue commands. Descriptions gain their section prefix in `genos-debug`.
#[must_use]
pub fn command_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "select".into(),
            description: "Select one object in the editor, so the Selection panel shows its bill. kind is floor, wall, solid, light or model. Give id (index:generation from list_entities) or name. The editor runs this as a drive.".into(),
            schema: object_schema(
                &["kind"],
                &[
                    ("kind", "floor, wall, solid, light or model."),
                    ("id", "The entity id from list_entities (index:generation)."),
                    ("name", "The object's name in the editor."),
                    ("scene", "An open scene by name. The scene in view when left out."),
                ],
            ),
        },
        CommandSpec {
            name: "list_entities".into(),
            description: "Every placed object and each mesh of the open model: id, name, transform, components. A scene id is index:generation and stays until that object is removed.".into(),
            schema: object_schema(&[], &[("scene", "An open scene by name. The scene in view when left out."),]),
        },
        CommandSpec {
            name: "get_entity".into(),
            description: "One entity by id. Meshes give vertex and submesh counts. Materials give PBR factors and texture slots with paths. Clips and the skeleton are included when the entity has them.".into(),
            schema: object_schema(
                &["id"],
                &[("id", "The entity id from list_entities."), ("scene", "An open scene by name. The scene in view when left out."),],
            ),
        },
        CommandSpec {
            name: "entities_in_view".into(),
            description: "Entities whose bounds meet the current camera frustum, sorted by screen coverage, then distance, then id.".into(),
            schema: view_schema(),
        },
        CommandSpec {
            name: "get_asset".into(),
            description: "Metadata for a file: glTF, OBJ, a material text, an image, .gcook, or .gtex. path is the file.".into(),
            schema: object_schema(&["path"], &[("path", "File path of the asset.")]),
        },
        CommandSpec {
            name: "set_transform".into(),
            description: "Set translation, rotation, and scale on one entity. Omitted fields stay. A solid stores yaw and size; a model stores the three values.".into(),
            schema: object_schema(
                &["id"],
                &[
                    ("id", "The entity id."),
                    ("scene", "An open scene by name. The scene in view when left out."),
                    ("translation", "Three numbers, metres."),
                    ("rotation", "A quaternion, xyzw."),
                    ("scale", "Three numbers."),
                ],
            ),
        },
        CommandSpec {
            name: "set_material".into(),
            description: "Replace one PBR slot path or the metallic, roughness, and base colour of an entity.".into(),
            schema: object_schema(
                &["id"],
                &[
                    ("id", "The entity id."),
                    ("scene", "An open scene by name. The scene in view when left out."),
                    ("slot", "base_color, metallic_roughness, normal, occlusion, or emissive."),
                    ("path", "Texture file path for that slot."),
                    ("metallic", "0 to 1."),
                    ("roughness", "0 to 1."),
                    ("base_color", "Three or four numbers."),
                ],
            ),
        },
        CommandSpec {
            name: "spawn".into(),
            description: "Load a glTF file and add its instances as scene-store rows. The reply is the first new id.".into(),
            schema: object_schema(&["asset"], &[("asset", "File path of the glTF."), ("scene", "An open scene by name. The scene in view when left out."),]),
        },
        CommandSpec {
            name: "delete".into(),
            description: "Remove one entity. The floor stays.".into(),
            schema: object_schema(&["id"], &[("id", "The entity id."), ("scene", "An open scene by name. The scene in view when left out."),]),
        },
        CommandSpec {
            name: "undo".into(),
            description: "Put the scene back to where it was before the last edit. One call undoes one edit.".into(),
            schema: object_schema(&[], &[("scene", "An open scene by name. The scene in view when left out."),]),
        },
    ]
}

fn object_schema(required: &[&str], fields: &[(&str, &str)]) -> Value {
    let mut properties = Vec::new();
    for (name, description) in fields {
        if *name == "none" {
            continue;
        }
        let mut field = field_type(name);
        field.push(("description".to_string(), json::string(*description)));
        properties.push(((*name).to_string(), Value::Object(field)));
    }
    json::object([
        ("type", json::string("object")),
        ("properties", Value::Object(properties)),
        (
            "required",
            json::array(required.iter().copied().map(json::string).collect()),
        ),
        ("additionalProperties", json::bool(false)),
    ])
}

/// The JSON type of a field these tools share, by its name. Every field
/// was declared a string, so a client sent `"[1, 2, 3]"` for a translation
/// and the tool refused it as not three numbers.
fn field_type(name: &str) -> Vec<(String, Value)> {
    let numbers = |min: i64, max: i64| {
        vec![
            ("type".to_string(), json::string("array")),
            ("items".to_string(), json::object([("type", json::string("number"))])),
            ("minItems".to_string(), json::int(min)),
            ("maxItems".to_string(), json::int(max)),
        ]
    };
    match name {
        "translation" | "scale" => numbers(3, 3),
        "rotation" => numbers(4, 4),
        "base_color" => numbers(3, 4),
        "metallic" | "roughness" => vec![
            ("type".to_string(), json::string("number")),
            ("minimum".to_string(), json::int(0)),
            ("maximum".to_string(), json::int(1)),
        ],
        _ => vec![("type".to_string(), json::string("string"))],
    }
}

fn view_schema() -> Value {
    json::object([
        ("type", json::string("object")),
        (
            "properties",
            json::object([
                (
                    "aspect",
                    json::object([
                        ("type", json::string("number")),
                        ("exclusiveMinimum", json::float(0.0)),
                        (
                            "description",
                            json::string(
                                "Width divided by height. Default is the picture's aspect.",
                            ),
                        ),
                    ]),
                ),
                (
                    "limit",
                    json::object([
                        ("type", json::string("integer")),
                        ("minimum", json::int(0)),
                        (
                            "description",
                            json::string("Cap the returned rows. Default is every hit."),
                        ),
                    ]),
                ),
            ]),
        ),
        ("required", json::array(vec![])),
        ("additionalProperties", json::bool(false)),
    ])
}

/// Run one inspection command. `name` is the registered name.
///
/// # Errors
///
/// The arguments do not match the schema, the id is not live, the path cannot
/// be read, or no camera has been published.
pub fn dispatch(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_entities" => {
            only(args, &["scene"])?;
            let target = crate::open_scenes::target(args)?;
            Ok(json::array(live_rows(&target).iter().map(summary).collect()))
        }
        "get_entity" => {
            only(args, &["id", "scene"])?;
            let id = required_str(args, "id")?;
            let target = crate::open_scenes::target(args)?;
            let record = live_rows(&target)
                .into_iter()
                .find(|record| record.id == id)
                .ok_or_else(|| format!("unknown entity {id}"))?;
            Ok(entity_value(&record))
        }
        "set_transform" => set_transform(args),
        "set_material" => set_material(args),
        "spawn" => spawn(args),
        "delete" => delete_entity(args),
        "undo" => undo(args),
        "entities_in_view" => entities_in_view(args),
        "get_asset" => {
            only(args, &["path"])?;
            let path = required_str(args, "path")?;
            read_asset(Path::new(&path))
        }
        _ => Err(format!("unknown command {name}")),
    }
}

/// Copy the frame's scene into the host, unless an edit is waiting to be copied back.
/// A pending mesh workspace is written onto `scene` first, so those rows are the ones adopted.
pub fn pull_drawn(scene: &mut Scene, camera: &Camera) {
    if let Some(mesh) = lock().pending_mesh.clone() {
        attach_mesh(scene, &mesh);
    }
    let Some(host) = lock().host.clone() else {
        return;
    };
    if !host.is_dirty() {
        host.adopt_drawn(scene, camera);
    }
}

/// The next drawn scene does not keep the previous workspace's model rows.
pub fn clear_pending_mesh() {
    lock().pending_mesh = None;
}

/// Copy a pending edit onto the scene the frame draws.
pub fn push_edits(scene: &mut Scene) {
    let Some(host) = lock().host.clone() else {
        return;
    };
    if host.take_dirty() {
        scene.clone_from(&host.scene_clone());
    }
}

fn bound() -> Result<crate::live::Host, String> {
    lock().host.clone().ok_or_else(|| "no scene is bound".to_string())
}

fn set_transform(args: &Value) -> Result<Value, String> {
    only(args, &["id", "translation", "rotation", "scale", "scene"])?;
    let id = required_str(args, "id")?;
    let translation = optional_vec3(args, "translation")?;
    let rotation = optional_vec4(args, "rotation")?;
    let scale = optional_vec3(args, "scale")?;
    let target = crate::open_scenes::target(args)?;
    let host = bound()?;
    let before = scene_of(&target, &host)?;
    let mut next = before.clone();
    apply_transform(&mut next, &id, translation, rotation, scale)?;
    commit(&target, &host, &before, &next)?;
    Ok(edited(&target, &id))
}

fn set_material(args: &Value) -> Result<Value, String> {
    only(args, &["id", "slot", "path", "metallic", "roughness", "base_color", "scene"])?;
    let id = required_str(args, "id")?;
    let slot = args.get("slot").and_then(Value::as_str).map(str::to_string);
    let path = match args.get("path") {
        None => None,
        Some(Value::String(path)) => Some(path.clone()),
        Some(_) => return Err("path is a string".into()),
    };
    let metallic = optional_f32(args, "metallic")?;
    let roughness = optional_f32(args, "roughness")?;
    let base_color = optional_color(args)?;
    let target = crate::open_scenes::target(args)?;
    let host = bound()?;
    let before = scene_of(&target, &host)?;
    let mut next = before.clone();
    apply_material(&mut next, &id, slot.as_deref(), path, metallic, roughness, base_color)?;
    commit(&target, &host, &before, &next)?;
    Ok(edited(&target, &id))
}

fn spawn(args: &Value) -> Result<Value, String> {
    only(args, &["asset", "scene"])?;
    let asset = required_str(args, "asset")?;
    let loaded = load_gltf_file(Path::new(&asset)).map_err(|err| err.to_string())?;
    let target = crate::open_scenes::target(args)?;
    let host = bound()?;
    let before = scene_of(&target, &host)?;
    let mut next = before.clone();
    let prior: Vec<SceneHandle> = next.models().map(|(handle, _)| handle).collect();
    attach_gltf(&mut next, Path::new(&asset), &loaded);
    let handle = next
        .models()
        .map(|(handle, _)| handle)
        .find(|handle| !prior.contains(handle))
        .ok_or_else(|| "the asset has no instances".to_string())?;
    let id = format!("{}:{}", handle.index(), handle.generation());
    commit(&target, &host, &before, &next)?;
    Ok(edited(&target, &id))
}

fn delete_entity(args: &Value) -> Result<Value, String> {
    only(args, &["id", "scene"])?;
    let id = required_str(args, "id")?;
    let target = crate::open_scenes::target(args)?;
    let host = bound()?;
    let before = scene_of(&target, &host)?;
    let mut next = before.clone();
    apply_delete(&mut next, &id)?;
    commit(&target, &host, &before, &next)?;
    Ok(edited(&target, &id))
}

fn undo(args: &Value) -> Result<Value, String> {
    only(args, &["scene"])?;
    let target = crate::open_scenes::target(args)?;
    check_writable(&target)?;
    target.request_undo()?;
    Ok(json::object([("undo_steps", steps(&target))]))
}

/// Write the scene file for a scene the editor changed (an undo).
///
/// # Errors
///
/// The file cannot be written.
pub fn save_scene(scene: &Scene) -> Result<(), String> {
    write_scene(scene)
}

/// The scene a tool call reads: the host's, or a copy the editor published.
fn scene_of(target: &crate::open_scenes::Target, host: &crate::live::Host) -> Result<Scene, String> {
    match target {
        crate::open_scenes::Target::Viewed => Ok(host.scene_clone()),
        crate::open_scenes::Target::Other(name) => {
            target.other_scene().ok_or_else(|| format!("no open scene {name}"))
        }
    }
}

fn commit(
    target: &crate::open_scenes::Target,
    host: &crate::live::Host,
    before: &Scene,
    next: &Scene,
) -> Result<(), String> {
    if next == before {
        return Ok(());
    }
    check_writable(target)?;
    if *target == crate::open_scenes::Target::Viewed {
        host.with_scene(|scene| scene.clone_from(next));
        host.mark_dirty();
        target.note_edit();
        write_scene(next)
    } else {
        target.commit_other(next);
        target.note_edit();
        Ok(())
    }
}

fn steps(target: &crate::open_scenes::Target) -> Value {
    json::int(i64::try_from(target.undo_steps()).unwrap_or(i64::MAX))
}

fn edited(target: &crate::open_scenes::Target, id: &str) -> Value {
    json::object([("id", json::string(id)), ("undo_steps", steps(target))])
}

fn apply_transform(
    scene: &mut Scene,
    id: &str,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
) -> Result<(), String> {
    let handle = parse_id(id)?;
    let found = scene.models().find(|(item, _)| *item == handle).map(|(_, model)| model.clone());
    if let Some(mut model) = found {
        if let Some(value) = translation {
            model.translation = value;
            model.center = value;
        }
        if let Some(value) = rotation {
            model.rotation = value;
        }
        if let Some(value) = scale {
            model.scale = value;
        }
        return scene.replace_model(handle, model).map_err(|err| err.to_string());
    }
    if scene.floor_handle() == handle {
        if let Some(value) = translation {
            scene.floor.position = Vec3::new(value[0], value[1], value[2]);
        }
        if let Some(value) = scale {
            scene.floor.half_x = value[0];
            scene.floor.half_z = value[2];
        }
        scene.sync_floor();
        return Ok(());
    }
    if let Some(index) = (0..scene.solid_len()).find(|index| scene.solid_handle(*index) == Some(handle)) {
        if let Some(value) = translation {
            scene.move_object(handle, value[0], value[1], value[2]).map_err(|err| err.to_string())?;
        }
        if let Some(value) = rotation {
            let turn = Quat { x: value[0], y: value[1], z: value[2], w: value[3] };
            scene.set_rotation(handle, turn).map_err(|err| err.to_string())?;
        }
        if let Some(value) = scale {
            let solid = scene.solid_at_mut(index).ok_or_else(|| format!("unknown entity {id}"))?;
            solid.size = value[0];
            solid.height = value[1];
        }
        return Ok(());
    }
    if let Some(index) = (0..scene.wall_len()).find(|index| scene.wall_handle(*index) == Some(handle)) {
        let wall = scene.wall_at_mut(index).ok_or_else(|| format!("unknown entity {id}"))?;
        if let Some(value) = translation {
            wall.position = Vec3::new(value[0], value[1], value[2]);
        }
        if let Some(value) = scale {
            wall.half_x = value[0];
            wall.half_z = value[2];
            wall.height = value[1];
        }
        return Ok(());
    }
    if let Some(index) = (0..scene.light_len()).find(|index| scene.light_handle(*index) == Some(handle)) {
        let light = scene.light_at_mut(index).ok_or_else(|| format!("unknown entity {id}"))?;
        if let Some(value) = translation {
            light.position = Vec3::new(value[0], value[1], value[2]);
        }
        return Ok(());
    }
    Err(format!("unknown entity {id}"))
}

fn apply_material(
    scene: &mut Scene,
    id: &str,
    slot: Option<&str>,
    path: Option<String>,
    metallic: Option<f32>,
    roughness: Option<f32>,
    base_color: Option<[f32; 4]>,
) -> Result<(), String> {
    let handle = parse_id(id)?;
    let found = scene.models().find(|(item, _)| *item == handle).map(|(_, model)| model.clone());
    if let Some(mut model) = found {
        let material = model.materials.first_mut().ok_or_else(|| format!("{id} has no material"))?;
        if let Some(value) = metallic {
            material.metallic = value;
        }
        if let Some(value) = roughness {
            material.roughness = value;
        }
        if let Some(value) = base_color {
            material.base_color = value;
        }
        if let Some(name) = slot {
            let found = material.slots.iter_mut().find(|item| item.slot == name);
            let found = found.ok_or_else(|| format!("{id} has no {name} slot"))?;
            if let Some(path) = path {
                found.path = Some(path);
            }
        } else if path.is_some() {
            return Err("path needs a slot".into());
        }
        return scene.replace_model(handle, model).map_err(|err| err.to_string());
    }
    let color = base_color.map(|value| [value[0], value[1], value[2]]);
    let solid_index =
        (0..scene.solid_len()).find(|index| scene.solid_handle(*index) == Some(handle));
    let is_floor = scene.floor_handle() == handle;
    if let Some(color) = color {
        if let Some(index) = solid_index {
            scene
                .solid_at_mut(index)
                .ok_or_else(|| format!("unknown entity {id}"))?
                .color = color;
            return Ok(());
        }
        if is_floor {
            scene.floor.color = color;
            scene.sync_floor();
            return Ok(());
        }
    }
    if solid_index.is_some() || is_floor {
        return Err(format!("{id} stores base_color only"));
    }
    if (0..scene.wall_len()).any(|index| scene.wall_handle(index) == Some(handle))
        || (0..scene.light_len()).any(|index| scene.light_handle(index) == Some(handle))
    {
        return Err(format!("{id} stores no material"));
    }
    Err(format!("unknown entity {id}"))
}

fn apply_delete(scene: &mut Scene, id: &str) -> Result<(), String> {
    let handle = parse_id(id)?;
    if scene.floor_handle() == handle {
        return Err("the floor stays".into());
    }
    if scene.models().any(|(item, _)| item == handle) {
        return scene.despawn_model(handle).map(|_| ()).map_err(|err| err.to_string());
    }
    if let Some(index) = (0..scene.solid_len()).find(|index| scene.solid_handle(*index) == Some(handle)) {
        scene.remove_solid(index);
        return Ok(());
    }
    if let Some(index) = (0..scene.wall_len()).find(|index| scene.wall_handle(*index) == Some(handle)) {
        scene.remove_wall(index);
        return Ok(());
    }
    if let Some(index) = (0..scene.light_len()).find(|index| scene.light_handle(*index) == Some(handle)) {
        scene.remove_light(index);
        return Ok(());
    }
    Err(format!("unknown entity {id}"))
}

fn parse_id(id: &str) -> Result<SceneHandle, String> {
    let (index, generation) = id.split_once(':').ok_or_else(|| format!("unknown entity {id}"))?;
    let index = index.parse().map_err(|_| format!("unknown entity {id}"))?;
    let generation = generation.parse().map_err(|_| format!("unknown entity {id}"))?;
    SceneHandle::new(index, generation).ok_or_else(|| format!("unknown entity {id}"))
}

fn optional_f32(value: &Value, key: &str) -> Result<Option<f32>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(item) => {
            let number = item.as_f64().ok_or_else(|| format!("{key} is a number"))?;
            Ok(Some(narrow_f32(number)?))
        }
    }
}

fn optional_vec3(value: &Value, key: &str) -> Result<Option<[f32; 3]>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(item) => {
            let items = vec_n(item, 3)?;
            Ok(Some([items[0], items[1], items[2]]))
        }
    }
}

fn optional_vec4(value: &Value, key: &str) -> Result<Option<[f32; 4]>, String> {
    match value.get(key) {
        None => Ok(None),
        Some(item) => {
            let items = vec_n(item, 4)?;
            Ok(Some([items[0], items[1], items[2], items[3]]))
        }
    }
}

fn optional_color(value: &Value) -> Result<Option<[f32; 4]>, String> {
    match value.get("base_color") {
        None => Ok(None),
        Some(item) => {
            let items = item.as_array().ok_or_else(|| "base_color is an array".to_string())?;
            if items.len() == 3 {
                let rgb = vec_n(item, 3)?;
                return Ok(Some([rgb[0], rgb[1], rgb[2], 1.0]));
            }
            let rgba = vec_n(item, 4)?;
            Ok(Some([rgba[0], rgba[1], rgba[2], rgba[3]]))
        }
    }
}

fn vec_n(value: &Value, count: usize) -> Result<Vec<f32>, String> {
    let items = value.as_array().ok_or_else(|| "a vector is an array".to_string())?;
    if items.len() != count {
        return Err(format!("expected {count} numbers"));
    }
    items
        .iter()
        .map(|item| {
            let number = item
                .as_f64()
                .ok_or_else(|| "expected a number".to_string())?;
            narrow_f32(number)
        })
        .collect()
}

fn narrow_f32(value: f64) -> Result<f32, String> {
    if !value.is_finite() {
        return Err("expected a finite number".into());
    }
    format!("{value}")
        .parse::<f32>()
        .ok()
        .filter(|parsed| parsed.is_finite())
        .ok_or_else(|| "expected a finite number".into())
}

fn scene_path() -> std::path::PathBuf {
    lock().file.clone().unwrap_or_else(|| std::path::PathBuf::from("genos-debug/scene/scene.scene"))
}

/// Write the scene's saved objects into its scene file: the `model`,
/// `material`, `slot` and `solid` lines are replaced and every other line
/// stays. The new text goes to a temporary file that is renamed over the
/// old one, so a reader never sees half a file.
fn write_scene(scene: &Scene) -> Result<(), String> {
    let path = scene_path();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    let lines = genos_scene::saved::SavedObjects::from_scene(scene).lines();
    let old = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let text = genos_scene::saved::merge_into(&old, &lines);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("scene");
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, text).map_err(|err| format!("{}: {err}", temporary.display()))?;
    std::fs::rename(&temporary, &path).map_err(|err| {
        let _ = std::fs::remove_file(&temporary);
        format!("{}: {err}", path.display())
    })
}

/// `picking` and `timeout_s` for the screenshot tool.
///
/// # Errors
///
/// A field is the wrong type, or a field is not one of those two.
pub fn screenshot_request(args: &Value) -> Result<(bool, std::time::Duration), String> {
    only(args, &["picking", "timeout_s"])?;
    let picking = match args.get("picking") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err("picking is a boolean".into()),
    };
    let seconds = match args.get("timeout_s").and_then(Value::as_f64) {
        None => 5.0,
        Some(value) if value.is_finite() && value > 0.0 => value.clamp(0.1, 120.0),
        Some(_) => return Err("timeout_s is a positive number".into()),
    };
    Ok((picking, std::time::Duration::from_secs_f64(seconds)))
}

/// Text beside the screenshot image: path, byte length, size, and the picking gap.
#[must_use]
pub fn screenshot_text(png: &[u8], path: &Path, picking: bool) -> String {
    let mut pairs = vec![
        ("path".to_string(), json::string(path.display().to_string())),
        (
            "bytes".to_string(),
            json::int(i64::try_from(png.len()).unwrap_or(i64::MAX)),
        ),
    ];
    if let Some((width, height)) = png_size(png) {
        pairs.push(("width".to_string(), json::int(i64::from(width))));
        pairs.push(("height".to_string(), json::int(i64::from(height))));
    } else {
        pairs.push(("width".to_string(), Value::Null));
        pairs.push(("height".to_string(), Value::Null));
    }
    if picking {
        pairs.push(("picking".to_string(), Value::Null));
        pairs.push((
            "picking_reason".to_string(),
            json::string("the readback is the presented colour; there is no entity-id buffer"),
        ));
    }
    json::encode(&Value::Object(pairs))
}

/// Encode `bytes` as standard base64.
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut index = 0;
    while index + 3 <= bytes.len() {
        let chunk = (u32::from(bytes[index]) << 16)
            | (u32::from(bytes[index + 1]) << 8)
            | u32::from(bytes[index + 2]);
        push_base64(&mut out, TABLE, chunk, 4);
        index += 3;
    }
    let rest = bytes.len() - index;
    if rest == 1 {
        let chunk = u32::from(bytes[index]) << 16;
        push_base64(&mut out, TABLE, chunk, 2);
        out.push_str("==");
    } else if rest == 2 {
        let chunk = (u32::from(bytes[index]) << 16) | (u32::from(bytes[index + 1]) << 8);
        push_base64(&mut out, TABLE, chunk, 3);
        out.push('=');
    }
    out
}

fn push_base64(out: &mut String, table: &[u8; 64], chunk: u32, count: usize) {
    for shift in (0..4).rev().take(count) {
        let index = usize::try_from((chunk >> (6 * shift)) & 63).unwrap_or(0);
        out.push(char::from(table[index]));
    }
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

fn live_rows(target: &crate::open_scenes::Target) -> Vec<Record> {
    let Some(host) = lock().host.clone() else {
        return Vec::new();
    };
    let Ok(scene) = scene_of(target, &host) else {
        return Vec::new();
    };
    let mut records = scene_records(&scene);
    for (handle, model) in scene.models() {
        records.push(model_record(handle, model));
    }
    records
}

fn entities_in_view(args: &Value) -> Result<Value, String> {
    only(args, &["aspect", "limit"])?;
    let (camera, stored_aspect) = {
        let store = lock();
        let camera = store
            .camera
            .clone()
            .ok_or_else(|| "no camera has been published".to_string())?;
        (camera, store.aspect)
    };
    let aspect = match args.get("aspect").and_then(Value::as_f64) {
        Some(value) => {
            narrow_aspect(value).ok_or_else(|| "aspect is a positive number".to_string())?
        }
        None => stored_aspect,
    };
    let limit = match args.get("limit") {
        None => None,
        Some(value) => Some(
            usize::try_from(
                value
                    .as_u64()
                    .ok_or_else(|| "limit is an integer".to_string())?,
            )
            .unwrap_or(usize::MAX),
        ),
    };
    let matrix = view_proj(&camera, aspect);
    let eye = [camera.position.x, camera.position.y, camera.position.z];
    let mut hits: Vec<Hit> = live_rows(&crate::open_scenes::Target::Viewed)
        .into_iter()
        .filter(|record| in_view(&matrix, record.center, record.half))
        .map(|record| Hit {
            id: record.id.clone(),
            name: record.name.clone(),
            distance: distance(eye, record.center),
            coverage: coverage(&camera, aspect, record.center, record.half),
        })
        .collect();
    hits.sort_by(|left, right| {
        right
            .coverage
            .total_cmp(&left.coverage)
            .then(left.distance.total_cmp(&right.distance))
            .then(left.id.cmp(&right.id))
    });
    if let Some(limit) = limit {
        hits.truncate(limit);
    }
    Ok(json::array(hits.iter().map(hit_value).collect()))
}

struct Hit {
    id: String,
    name: String,
    distance: f32,
    coverage: f32,
}

fn hit_value(hit: &Hit) -> Value {
    obj(vec![
        ("id", json::string(hit.id.clone())),
        ("name", json::string(hit.name.clone())),
        ("distance", f32_value(hit.distance)),
        ("screen_coverage", f32_value(hit.coverage)),
    ])
}

fn in_view(view: &[f32; 16], center: [f32; 3], half: [f32; 3]) -> bool {
    let row = |r: usize| [view[r], view[4 + r], view[8 + r], view[12 + r]];
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    let r0 = row(0);
    let r1 = row(1);
    let r2 = row(2);
    let r3 = row(3);
    let planes = [
        add(r3, r0),
        sub(r3, r0),
        add(r3, r1),
        sub(r3, r1),
        r2,
        sub(r3, r2),
    ];
    planes
        .iter()
        .all(|plane| !fully_outside(*plane, center, half))
}

fn fully_outside(plane: [f32; 4], center: [f32; 3], half: [f32; 3]) -> bool {
    let extent = half[0] * plane[0].abs() + half[1] * plane[1].abs() + half[2] * plane[2].abs();
    let signed = plane[0] * center[0] + plane[1] * center[1] + plane[2] * center[2] + plane[3];
    signed + extent < 0.0
}

fn coverage(camera: &Camera, aspect: f32, center: [f32; 3], half: [f32; 3]) -> f32 {
    let mut min = [1.0_f32, 1.0];
    let mut max = [0.0_f32, 0.0];
    let mut seen = false;
    for corner in corners(center, half) {
        let Some(uv) = genos_scene::viewport_uv(camera, aspect, corner) else {
            continue;
        };
        seen = true;
        min[0] = min[0].min(uv[0].clamp(0.0, 1.0));
        min[1] = min[1].min(uv[1].clamp(0.0, 1.0));
        max[0] = max[0].max(uv[0].clamp(0.0, 1.0));
        max[1] = max[1].max(uv[1].clamp(0.0, 1.0));
    }
    if !seen {
        return 1.0;
    }
    ((max[0] - min[0]) * (max[1] - min[1])).max(0.0)
}

fn corners(center: [f32; 3], half: [f32; 3]) -> [[f32; 3]; 8] {
    let mut out = [[0.0; 3]; 8];
    for (index, corner) in out.iter_mut().enumerate() {
        for (axis, value) in corner.iter_mut().enumerate() {
            let sign = if index & (1 << axis) == 0 { -1.0 } else { 1.0 };
            *value = center[axis] + half[axis] * sign;
        }
    }
    out
}

fn distance(from: [f32; 3], to: [f32; 3]) -> f32 {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn summary(record: &Record) -> Value {
    obj(vec![
        ("id", json::string(record.id.clone())),
        ("name", json::string(record.name.clone())),
        ("transform", transform_value(record)),
        ("components", strings(&record.components)),
    ])
}

fn entity_value(record: &Record) -> Value {
    obj(vec![
        ("id", json::string(record.id.clone())),
        ("name", json::string(record.name.clone())),
        ("transform", transform_value(record)),
        ("components", strings(&record.components)),
        (
            "parent",
            record
                .parent
                .as_ref()
                .map_or(Value::Null, |id| json::string(id.clone())),
        ),
        (
            "asset",
            record
                .asset
                .as_ref()
                .map_or(Value::Null, |path| json::string(path.clone())),
        ),
        (
            "meshes",
            json::array(record.detail.meshes.iter().map(mesh_value).collect()),
        ),
        (
            "materials",
            json::array(record.detail.materials.iter().map(material_value).collect()),
        ),
        (
            "clips",
            json::array(record.detail.clips.iter().map(clip_value).collect()),
        ),
        (
            "skeleton",
            record
                .detail
                .skeleton
                .as_ref()
                .map_or(Value::Null, skeleton_value),
        ),
        (
            "analytic",
            record
                .detail
                .analytic
                .as_ref()
                .map_or(Value::Null, analytic_value),
        ),
    ])
}

fn transform_value(record: &Record) -> Value {
    obj(vec![
        ("translation", v3(record.translation)),
        ("rotation", v4(record.rotation)),
        ("scale", v3(record.scale)),
    ])
}

fn mesh_value(mesh: &MeshInfo) -> Value {
    obj(vec![
        ("name", json::string(mesh.name.clone())),
        ("vertices", count(mesh.vertices)),
        ("submeshes", count(mesh.submeshes)),
        ("triangles", count(mesh.triangles)),
        ("source", json::string(mesh.source)),
    ])
}

fn material_value(material: &MaterialInfo) -> Value {
    obj(vec![
        ("name", json::string(material.name.clone())),
        ("base_color", v4(material.base_color)),
        ("metallic", f32_value(material.metallic)),
        ("roughness", f32_value(material.roughness)),
        ("emissive", v3(material.emissive)),
        (
            "slots",
            json::array(material.slots.iter().map(slot_value).collect()),
        ),
    ])
}

fn slot_value(slot: &SlotInfo) -> Value {
    obj(vec![
        ("slot", json::string(slot.slot)),
        (
            "path",
            slot.path
                .as_ref()
                .map_or(Value::Null, |path| json::string(path.clone())),
        ),
        ("texcoord", json::int(i64::from(slot.texcoord))),
        ("image", slot.image.map_or(Value::Null, count)),
    ])
}

fn clip_value(clip: &ClipInfo) -> Value {
    obj(vec![
        ("name", json::string(clip.name.clone())),
        ("duration", f32_value(clip.duration)),
        ("skin", clip.skin.map_or(Value::Null, count)),
    ])
}

fn skeleton_value(skeleton: &SkeletonInfo) -> Value {
    obj(vec![
        ("name", json::string(skeleton.name.clone())),
        (
            "joints",
            json::array(
                skeleton
                    .joints
                    .iter()
                    .map(|joint| {
                        obj(vec![
                            ("name", json::string(joint.name.clone())),
                            (
                                "parent",
                                joint
                                    .parent
                                    .map_or(Value::Null, |index| json::int(i64::from(index))),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn analytic_value(analytic: &Analytic) -> Value {
    obj(vec![
        ("kind", json::string(analytic.kind)),
        ("shape", analytic.shape.map_or(Value::Null, json::string)),
        ("size", analytic.size.map_or(Value::Null, v3)),
        ("color", v3(analytic.color)),
    ])
}

fn scene_records(scene: &Scene) -> Vec<Record> {
    let mut records = Vec::new();
    let floor = vec3_of(scene.floor_translation());
    records.push(placed(
        scene,
        scene.floor_handle(),
        "floor",
        vec!["floor".into()],
        floor_detail(scene),
        Pose {
            translation: floor,
            yaw: 0.0,
            center: floor,
            half: [scene.floor.half_x, 0.5, scene.floor.half_z],
        },
    ));
    push_walls(scene, &mut records);
    for (index, solid) in scene.solids().enumerate() {
        let Some(handle) = scene.solid_handle(index) else {
            continue;
        };
        let place = scene.solid_point(index, solid.position);
        let yaw = scene.solid_yaw(index);
        let reach = solid_reach(solid, yaw);
        let center = scene.solid_point(
            index,
            genos_scene::Vec3::new(
                solid.position.x,
                solid.position.y + solid.height * 0.5,
                solid.position.z,
            ),
        );
        records.push(placed(
            scene,
            handle,
            "solid",
            vec!["solid".into()],
            solid_detail(solid),
            Pose {
                translation: vec3_of(place),
                yaw,
                center: vec3_of(center),
                half: [reach, solid.height * 0.5, reach],
            },
        ));
    }
    for (index, light) in scene.lights().enumerate() {
        let Some(handle) = scene.light_handle(index) else {
            continue;
        };
        let place = scene.light_translation(index);
        let at = vec3_of(place);
        records.push(placed(
            scene,
            handle,
            "light",
            vec!["light".into()],
            Detail {
                meshes: Vec::new(),
                materials: vec![paint("light", light.color)],
                clips: Vec::new(),
                skeleton: None,
                analytic: Some(Analytic {
                    kind: "light",
                    shape: None,
                    size: None,
                    color: light.color,
                }),
            },
            Pose {
                translation: at,
                yaw: scene.light_yaw(index),
                center: at,
                half: [0.05, 0.05, 0.05],
            },
        ));
    }
    records
}

#[derive(Clone, Copy)]
struct Pose {
    translation: [f32; 3],
    yaw: f32,
    center: [f32; 3],
    half: [f32; 3],
}

fn push_walls(scene: &Scene, records: &mut Vec<Record>) {
    for (index, wall) in scene.walls().enumerate() {
        let Some(handle) = scene.wall_handle(index) else {
            continue;
        };
        let place = scene.wall_point(index, wall.position);
        let yaw = scene.wall_yaw(index);
        let (half_x, half_z) = yaw_half(wall.half_x, wall.half_z, yaw);
        let center = scene.wall_point(
            index,
            genos_scene::Vec3::new(
                wall.position.x,
                wall.position.y + wall.base + wall.height * 0.5,
                wall.position.z,
            ),
        );
        records.push(placed(
            scene,
            handle,
            "wall",
            vec!["wall".into()],
            wall_detail(wall),
            Pose {
                translation: vec3_of(place),
                yaw,
                center: vec3_of(center),
                half: [half_x, wall.height * 0.5, half_z],
            },
        ));
    }
}

fn placed(
    scene: &Scene,
    handle: SceneHandle,
    name: &str,
    mut components: Vec<String>,
    detail: Detail,
    pose: Pose,
) -> Record {
    let parent = scene
        .object_world()
        .get::<Parent>(handle)
        .map(|parent| handle_id(parent.of));
    if parent.is_some() {
        components.push("parent".into());
    }
    Record {
        id: handle_id(handle),
        name: name.into(),
        translation: pose.translation,
        rotation: yaw_quat(pose.yaw),
        scale: [1.0, 1.0, 1.0],
        components,
        parent,
        asset: None,
        center: pose.center,
        half: pose.half,
        detail,
    }
}

fn handle_id(handle: SceneHandle) -> String {
    format!("{}:{}", handle.index(), handle.generation())
}

fn floor_detail(scene: &Scene) -> Detail {
    Detail {
        meshes: vec![MeshInfo {
            name: "floor".into(),
            vertices: 4,
            submeshes: 1,
            triangles: 2,
            source: "analytic",
        }],
        materials: vec![paint("floor", scene.floor.color)],
        clips: Vec::new(),
        skeleton: None,
        analytic: Some(Analytic {
            kind: "floor",
            shape: None,
            size: Some([scene.floor.half_x * 2.0, 1.0, scene.floor.half_z * 2.0]),
            color: scene.floor.color,
        }),
    }
}

fn wall_detail(wall: &Wall) -> Detail {
    Detail {
        meshes: vec![box_mesh("wall")],
        materials: vec![paint("wall", wall.color)],
        clips: Vec::new(),
        skeleton: None,
        analytic: Some(Analytic {
            kind: "wall",
            shape: Some("box"),
            size: Some([wall.half_x * 2.0, wall.height, wall.half_z * 2.0]),
            color: wall.color,
        }),
    }
}

fn solid_detail(solid: &Solid) -> Detail {
    let (vertices, triangles) = match solid.shape {
        Shape::Square => (8, 12),
        Shape::Circle => (CIRCLE_SEGMENTS * 2 + 2, CIRCLE_SEGMENTS * 4),
    };
    let shape = match solid.shape {
        Shape::Square => "square",
        Shape::Circle => "circle",
    };
    Detail {
        meshes: vec![MeshInfo {
            name: shape.into(),
            vertices,
            submeshes: 1,
            triangles,
            source: "analytic",
        }],
        materials: vec![paint("solid", solid.color)],
        clips: Vec::new(),
        skeleton: None,
        analytic: Some(Analytic {
            kind: "solid",
            shape: Some(shape),
            size: Some([solid.size, solid.height, solid.size]),
            color: solid.color,
        }),
    }
}

fn box_mesh(name: &str) -> MeshInfo {
    MeshInfo {
        name: name.into(),
        vertices: 8,
        submeshes: 1,
        triangles: 12,
        source: "analytic",
    }
}

fn paint(name: &str, color: [f32; 3]) -> MaterialInfo {
    MaterialInfo {
        name: name.into(),
        base_color: [color[0], color[1], color[2], 1.0],
        metallic: 0.0,
        roughness: 1.0,
        emissive: [0.0, 0.0, 0.0],
        slots: Vec::new(),
    }
}

fn yaw_half(half_x: f32, half_z: f32, yaw: f32) -> (f32, f32) {
    if yaw == 0.0 {
        (half_x, half_z)
    } else {
        let (sin, cos) = yaw.sin_cos();
        (
            half_x * cos.abs() + half_z * sin.abs(),
            half_x * sin.abs() + half_z * cos.abs(),
        )
    }
}

fn solid_reach(solid: &Solid, yaw: f32) -> f32 {
    let half = solid.size * 0.5;
    match solid.shape {
        Shape::Circle => half,
        Shape::Square => half * (yaw.cos().abs() + yaw.sin().abs()),
    }
}

fn yaw_quat(yaw: f32) -> [f32; 4] {
    let turn = Quat::from_axis_angle(Vec3::Y, yaw);
    [turn.x, turn.y, turn.z, turn.w]
}

fn gltf_models(path: &Path, scene: &GltfScene) -> Vec<Model> {
    gltf_records(path, scene).iter().map(model_from_record).collect()
}

fn mesh_models(mesh: &MeshInspection) -> Vec<Model> {
    mesh_records(mesh).iter().map(model_from_record).collect()
}

fn sync_models(scene: &mut Scene, asset: &str, models: Vec<Model>) {
    let existing: Vec<SceneHandle> = scene
        .models()
        .filter(|(_, model)| model.asset == asset)
        .map(|(handle, _)| handle)
        .collect();
    if existing.len() == models.len() {
        for (handle, model) in existing.into_iter().zip(models) {
            let _ = scene.replace_model(handle, model);
        }
        return;
    }
    for handle in existing {
        let _ = scene.despawn_model(handle);
    }
    for model in models {
        let _ = scene.spawn_model(model);
    }
}

fn model_from_record(record: &Record) -> Model {
    let mesh = record.detail.meshes.first();
    Model {
        name: record.name.clone(),
        asset: record.asset.clone().unwrap_or_default(),
        source: mesh.map_or("model", |item| item.source).to_string(),
        translation: record.translation,
        rotation: record.rotation,
        scale: record.scale,
        vertices: mesh.map_or(0, |item| item.vertices),
        submeshes: mesh.map_or(0, |item| item.submeshes),
        triangles: mesh.map_or(0, |item| item.triangles),
        materials: record
            .detail
            .materials
            .iter()
            .map(|material| ModelMaterial {
                name: material.name.clone(),
                slots: material
                    .slots
                    .iter()
                    .map(|slot| ModelSlot {
                        slot: slot.slot.to_string(),
                        path: slot.path.clone(),
                        texcoord: slot.texcoord,
                        image: slot.image,
                    })
                    .collect(),
                base_color: material.base_color,
                metallic: material.metallic,
                roughness: material.roughness,
                emissive: material.emissive,
            })
            .collect(),
        clips: record
            .detail
            .clips
            .iter()
            .map(|clip| ModelClip {
                name: clip.name.clone(),
                duration: clip.duration,
                skin: clip.skin,
            })
            .collect(),
        joints: record.detail.skeleton.as_ref().map_or(Vec::new(), |skeleton| {
            skeleton
                .joints
                .iter()
                .map(|joint| ModelJoint {
                    name: joint.name.clone(),
                    parent: joint.parent,
                })
                .collect()
        }),
        skeleton: record.detail.skeleton.as_ref().map_or(String::new(), |skeleton| skeleton.name.clone()),
        center: record.center,
        half: record.half,
    }
}

fn model_record(handle: SceneHandle, model: &Model) -> Record {
    let source = match model.source.as_str() {
        "gltf" => "gltf",
        "mesh" => "mesh",
        _ => "model",
    };
    let mut components = vec!["mesh".into(), "transform".into()];
    if !model.joints.is_empty() {
        components.push("skin".into());
    }
    if !model.clips.is_empty() {
        components.push("clips".into());
    }
    Record {
        id: format!("{}:{}", handle.index(), handle.generation()),
        name: model.name.clone(),
        translation: model.translation,
        rotation: model.rotation,
        scale: model.scale,
        components,
        parent: None,
        asset: Some(model.asset.clone()),
        center: model.center,
        half: model.half,
        detail: Detail {
            meshes: vec![MeshInfo {
                name: model.name.clone(),
                vertices: model.vertices,
                submeshes: model.submeshes,
                triangles: model.triangles,
                source,
            }],
            materials: model
                .materials
                .iter()
                .map(|material| MaterialInfo {
                    name: material.name.clone(),
                    base_color: material.base_color,
                    metallic: material.metallic,
                    roughness: material.roughness,
                    emissive: material.emissive,
                    slots: material
                        .slots
                        .iter()
                        .map(|slot| SlotInfo {
                            slot: slot_name(&slot.slot),
                            path: slot.path.clone(),
                            texcoord: slot.texcoord,
                            image: slot.image,
                        })
                        .collect(),
                })
                .collect(),
            clips: model
                .clips
                .iter()
                .map(|clip| ClipInfo {
                    name: clip.name.clone(),
                    duration: clip.duration,
                    skin: clip.skin,
                })
                .collect(),
            skeleton: (!model.joints.is_empty()).then(|| SkeletonInfo {
                name: model.skeleton.clone(),
                joints: model
                    .joints
                    .iter()
                    .map(|joint| JointInfo {
                        name: joint.name.clone(),
                        parent: joint.parent,
                    })
                    .collect(),
            }),
            analytic: None,
        },
    }
}

fn slot_name(name: &str) -> &'static str {
    match name {
        "metallic_roughness" => "metallic_roughness",
        "normal" => "normal",
        "occlusion" => "occlusion",
        "emissive" => "emissive",
        _ => "base_color",
    }
}

fn gltf_records(path: &Path, scene: &GltfScene) -> Vec<Record> {
    scene
        .instances
        .iter()
        .enumerate()
        .map(|(index, instance)| {
            let mesh = scene.meshes.get(instance.mesh);
            let (translation, rotation, scale) = decompose(&instance.transform);
            let (center, half) =
                instance_bounds(scene, instance.mesh, &instance.transform, translation);
            let name = instance
                .node_name
                .clone()
                .or_else(|| mesh.and_then(|mesh| mesh.name.clone()))
                .unwrap_or_else(|| format!("mesh:{index}"));
            let mut components = vec!["mesh".into(), "transform".into()];
            let skeleton = instance
                .skin
                .and_then(|skin| scene.skins.get(skin).map(skeleton_of));
            if skeleton.is_some() {
                components.push("skin".into());
            }
            let clips: Vec<ClipInfo> = instance.skin.map_or(Vec::new(), |skin| {
                scene
                    .clips
                    .iter()
                    .filter(|clip| clip.skin == skin)
                    .map(clip_of)
                    .collect()
            });
            if !clips.is_empty() {
                components.push("clips".into());
            }
            Record {
                id: format!("gltf:{index}"),
                name,
                translation,
                rotation,
                scale,
                components,
                parent: None,
                asset: Some(path.display().to_string()),
                center,
                half,
                detail: Detail {
                    meshes: mesh.map_or(Vec::new(), |mesh| vec![gltf_mesh(mesh)]),
                    materials: mesh.map_or(Vec::new(), |mesh| mesh_materials(scene, mesh)),
                    clips,
                    skeleton,
                    analytic: None,
                },
            }
        })
        .collect()
}

fn gltf_mesh(mesh: &genos_load::GltfMesh) -> MeshInfo {
    let vertices = mesh
        .primitives
        .iter()
        .map(|primitive| primitive.positions.len())
        .sum::<usize>();
    let triangles = mesh
        .primitives
        .iter()
        .map(|primitive| primitive.indices.len() / 3)
        .sum::<usize>();
    MeshInfo {
        name: mesh.name.clone().unwrap_or_else(|| "mesh".into()),
        vertices: u64::try_from(vertices).unwrap_or(u64::MAX),
        submeshes: u64::try_from(mesh.primitives.len()).unwrap_or(u64::MAX),
        triangles: u64::try_from(triangles).unwrap_or(u64::MAX),
        source: "gltf",
    }
}

fn mesh_materials(scene: &GltfScene, mesh: &genos_load::GltfMesh) -> Vec<MaterialInfo> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for primitive in &mesh.primitives {
        let Some(index) = primitive.material else {
            continue;
        };
        if seen.contains(&index) {
            continue;
        }
        seen.push(index);
        if let Some(material) = scene.materials.get(index) {
            out.push(pbr_material(scene, material, index));
        }
    }
    out
}

fn pbr_material(scene: &GltfScene, material: &PbrMaterial, index: usize) -> MaterialInfo {
    let mut slots = Vec::new();
    push_slot(&mut slots, "base_color", material.base_color_texture, scene);
    push_slot(
        &mut slots,
        "metallic_roughness",
        material.metallic_roughness_texture,
        scene,
    );
    push_slot(&mut slots, "normal", material.normal_texture, scene);
    push_slot(&mut slots, "occlusion", material.occlusion_texture, scene);
    push_slot(&mut slots, "emissive", material.emissive_texture, scene);
    MaterialInfo {
        name: material
            .name
            .clone()
            .unwrap_or_else(|| format!("material:{index}")),
        base_color: material.base_color,
        metallic: material.metallic,
        roughness: material.roughness,
        emissive: material.emissive,
        slots,
    }
}

fn push_slot(
    slots: &mut Vec<SlotInfo>,
    name: &'static str,
    slot: Option<TextureSlot>,
    scene: &GltfScene,
) {
    let Some(slot) = slot else {
        return;
    };
    let path = scene
        .image_uris
        .get(slot.image)
        .and_then(std::clone::Clone::clone);
    slots.push(SlotInfo {
        slot: name,
        path,
        texcoord: slot.texcoord,
        image: u64::try_from(slot.image).ok(),
    });
}

fn skeleton_of(skin: &Skin) -> SkeletonInfo {
    SkeletonInfo {
        name: skin.name.clone().unwrap_or_else(|| "skeleton".into()),
        joints: skin
            .joints
            .iter()
            .map(|joint| JointInfo {
                name: joint.name.clone(),
                parent: u32::try_from(joint.parent).ok(),
            })
            .collect(),
    }
}

fn clip_of(clip: &Clip) -> ClipInfo {
    ClipInfo {
        name: clip.name.clone(),
        duration: clip.duration,
        skin: u64::try_from(clip.skin).ok(),
    }
}

fn instance_bounds(
    scene: &GltfScene,
    mesh: usize,
    transform: &[f32; 16],
    translation: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let Some(mesh) = scene.meshes.get(mesh) else {
        return (translation, [0.0; 3]);
    };
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for primitive in &mesh.primitives {
        for position in &primitive.positions {
            let point = genos_load::transform_point(transform, *position);
            any = true;
            for axis in 0..3 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
    }
    if !any {
        return (translation, [0.0; 3]);
    }
    let center = std::array::from_fn(|axis| f32::midpoint(min[axis], max[axis]));
    let half = std::array::from_fn(|axis| (max[axis] - min[axis]) * 0.5);
    (center, half)
}

fn decompose(m: &[f32; 16]) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let x = [m[0], m[1], m[2]];
    let y = [m[4], m[5], m[6]];
    let z = [m[8], m[9], m[10]];
    let translation = [m[12], m[13], m[14]];
    let scale = [length(x), length(y), length(z)];
    let rotation = if scale.iter().all(|axis| *axis > 1.0e-8) {
        quat_from_basis(
            scale_axis(x, scale[0]),
            scale_axis(y, scale[1]),
            scale_axis(z, scale[2]),
        )
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    (translation, rotation, scale)
}

fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn scale_axis(v: [f32; 3], scale: f32) -> [f32; 3] {
    [v[0] / scale, v[1] / scale, v[2] / scale]
}

fn quat_from_basis(x: [f32; 3], y: [f32; 3], z: [f32; 3]) -> [f32; 4] {
    let (m00, m01, m02) = (x[0], y[0], z[0]);
    let (m10, m11, m12) = (x[1], y[1], z[1]);
    let (m20, m21, m22) = (x[2], y[2], z[2]);
    let trace = m00 + m11 + m22;
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    }
}

fn mesh_records(mesh: &MeshInspection) -> Vec<Record> {
    let skeleton = mesh_skeleton(mesh);
    let clips: Vec<ClipInfo> = mesh
        .clips
        .iter()
        .map(|clip| ClipInfo {
            name: clip.name.clone(),
            duration: clip.duration,
            skin: None,
        })
        .collect();
    mesh.parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let center = [
                f32::midpoint(part.min[0], part.max[0]),
                f32::midpoint(part.min[1], part.max[1]) + mesh.lift,
                f32::midpoint(part.min[2], part.max[2]),
            ];
            let half = [
                (part.max[0] - part.min[0]) * 0.5,
                (part.max[1] - part.min[1]) * 0.5,
                (part.max[2] - part.min[2]) * 0.5,
            ];
            let mut components = vec!["mesh".into()];
            if skeleton.is_some() {
                components.push("skeleton".into());
            }
            if !clips.is_empty() {
                components.push("clips".into());
            }
            let id = if mesh
                .parts
                .iter()
                .filter(|other| other.object == part.object)
                .count()
                > 1
            {
                format!("mesh:{}:{index}", part.object)
            } else {
                format!("mesh:{}", part.object)
            };
            Record {
                id,
                name: part.name.clone(),
                translation: center,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
                components,
                parent: None,
                asset: Some(mesh.dir.clone()),
                center,
                half,
                detail: Detail {
                    meshes: vec![MeshInfo {
                        name: part.name.clone(),
                        vertices: part.vertices,
                        submeshes: part.submeshes,
                        triangles: part.triangles,
                        source: "mesh",
                    }],
                    materials: part
                        .texture_names
                        .iter()
                        .enumerate()
                        .map(|(slot_index, name)| MaterialInfo {
                            name: name.clone(),
                            base_color: [1.0, 1.0, 1.0, 1.0],
                            metallic: 0.0,
                            roughness: 1.0,
                            emissive: [0.0, 0.0, 0.0],
                            slots: vec![SlotInfo {
                                slot: "base_color",
                                path: part.texture_paths.get(slot_index).cloned().flatten(),
                                texcoord: 0,
                                image: None,
                            }],
                        })
                        .collect(),
                    clips: clips.clone(),
                    skeleton: skeleton.clone(),
                    analytic: None,
                },
            }
        })
        .collect()
}

fn mesh_skeleton(mesh: &MeshInspection) -> Option<SkeletonInfo> {
    if mesh.bones.is_empty() {
        return None;
    }
    let joints = mesh
        .bones
        .iter()
        .map(|bone| JointInfo {
            name: bone.name.clone(),
            parent: bone.parent.as_ref().and_then(|name| {
                mesh.bones
                    .iter()
                    .position(|other| other.name == *name)
                    .and_then(|index| u32::try_from(index).ok())
            }),
        })
        .collect();
    Some(SkeletonInfo {
        name: "rig".into(),
        joints,
    })
}

fn read_asset(path: &Path) -> Result<Value, String> {
    let kind = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match kind.as_str() {
        "gltf" | "glb" => {
            let scene = load_gltf_file(path).map_err(|err| format!("{}: {err}", path.display()))?;
            Ok(asset_value(path, &kind, &gltf_asset(&scene)))
        }
        "obj" => read_obj(path),
        "material" => read_material_file(path),
        "png" | "jpg" | "jpeg" => read_image_file(path),
        "gcook" => {
            let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
            let cooked =
                decode_geometry(&bytes).map_err(|err| format!("{}: {err}", path.display()))?;
            Ok(asset_value(path, "gcook", &cooked_asset(&cooked)))
        }
        "gtex" => read_gtex(path),
        _ => Err(format!("{}: unsupported asset {kind}", path.display())),
    }
}

struct ImageInfo {
    width: u32,
    height: u32,
    path: Option<String>,
}

struct AssetBody {
    meshes: Vec<MeshInfo>,
    materials: Vec<MaterialInfo>,
    clips: Vec<ClipInfo>,
    skeletons: Vec<SkeletonInfo>,
    images: Vec<ImageInfo>,
}

fn read_obj(path: &Path) -> Result<Value, String> {
    let mesh =
        load_mesh(&FileSource::new(path)).map_err(|err| format!("{}: {err}", path.display()))?;
    let triangles = mesh.triangles.len();
    let mut materials = Vec::new();
    for triangle in &mesh.triangles {
        let name = triangle
            .material
            .clone()
            .unwrap_or_else(|| "default".into());
        if materials.iter().any(|found: &String| found == &name) {
            continue;
        }
        materials.push(name);
    }
    let submeshes = u64::try_from(materials.len().max(1)).unwrap_or(1);
    Ok(asset_value(
        path,
        "obj",
        &AssetBody {
            meshes: vec![MeshInfo {
                name: path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("mesh")
                    .into(),
                vertices: u64::try_from(triangles.saturating_mul(3)).unwrap_or(u64::MAX),
                submeshes,
                triangles: u64::try_from(triangles).unwrap_or(u64::MAX),
                source: "obj",
            }],
            materials: materials
                .iter()
                .map(|name| MaterialInfo {
                    name: name.clone(),
                    base_color: [1.0, 1.0, 1.0, 1.0],
                    metallic: 0.0,
                    roughness: 1.0,
                    emissive: [0.0, 0.0, 0.0],
                    slots: Vec::new(),
                })
                .collect(),
            clips: Vec::new(),
            skeletons: Vec::new(),
            images: Vec::new(),
        },
    ))
}

fn read_material_file(path: &Path) -> Result<Value, String> {
    let material = load_material(&FileSource::new(path))
        .map_err(|err| format!("{}: {err}", path.display()))?;
    let mut info = paint("material", material.color);
    if let Some(texture) = material.texture {
        info.slots.push(SlotInfo {
            slot: "base_color",
            path: Some(texture),
            texcoord: 0,
            image: None,
        });
    }
    Ok(asset_value(
        path,
        "material",
        &AssetBody {
            meshes: Vec::new(),
            materials: vec![info],
            clips: Vec::new(),
            skeletons: Vec::new(),
            images: Vec::new(),
        },
    ))
}

fn read_image_file(path: &Path) -> Result<Value, String> {
    let image =
        load_image(&FileSource::new(path)).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(asset_value(
        path,
        "image",
        &AssetBody {
            meshes: Vec::new(),
            materials: Vec::new(),
            clips: Vec::new(),
            skeletons: Vec::new(),
            images: vec![ImageInfo {
                width: image.width,
                height: image.height,
                path: Some(path.display().to_string()),
            }],
        },
    ))
}

fn read_gtex(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let cooked = decode_images(&bytes).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(asset_value(
        path,
        "gtex",
        &AssetBody {
            meshes: Vec::new(),
            materials: Vec::new(),
            clips: Vec::new(),
            skeletons: Vec::new(),
            images: cooked
                .images
                .iter()
                .map(|image| ImageInfo {
                    width: image.width,
                    height: image.height,
                    path: None,
                })
                .collect(),
        },
    ))
}

fn gltf_asset(scene: &GltfScene) -> AssetBody {
    AssetBody {
        meshes: scene.meshes.iter().map(gltf_mesh).collect(),
        materials: scene
            .materials
            .iter()
            .enumerate()
            .map(|(index, material)| pbr_material(scene, material, index))
            .collect(),
        clips: scene.clips.iter().map(clip_of).collect(),
        skeletons: scene.skins.iter().map(skeleton_of).collect(),
        images: scene
            .images
            .iter()
            .enumerate()
            .map(|(index, image)| ImageInfo {
                width: image.width,
                height: image.height,
                path: scene
                    .image_uris
                    .get(index)
                    .and_then(std::clone::Clone::clone),
            })
            .collect(),
    }
}

fn cooked_asset(cooked: &CookedGeometry) -> AssetBody {
    AssetBody {
        meshes: cooked.meshes.iter().map(gltf_mesh).collect(),
        materials: Vec::new(),
        clips: Vec::new(),
        skeletons: Vec::new(),
        images: Vec::new(),
    }
}

fn asset_value(path: &Path, kind: &str, body: &AssetBody) -> Value {
    obj(vec![
        ("path", json::string(path.display().to_string())),
        ("kind", json::string(kind)),
        (
            "meshes",
            json::array(body.meshes.iter().map(mesh_value).collect()),
        ),
        (
            "materials",
            json::array(body.materials.iter().map(material_value).collect()),
        ),
        (
            "clips",
            json::array(body.clips.iter().map(clip_value).collect()),
        ),
        (
            "skeletons",
            json::array(body.skeletons.iter().map(skeleton_value).collect()),
        ),
        (
            "images",
            json::array(
                body.images
                    .iter()
                    .map(|image| {
                        obj(vec![
                            ("width", json::int(i64::from(image.width))),
                            ("height", json::int(i64::from(image.height))),
                            (
                                "path",
                                image
                                    .path
                                    .as_ref()
                                    .map_or(Value::Null, |path| json::string(path.clone())),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn only(value: &Value, allowed: &[&str]) -> Result<(), String> {
    let Value::Object(pairs) = value else {
        return Err("arguments are an object".into());
    };
    for (key, _) in pairs {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
    }
    Ok(())
}

fn required_str(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{key} is a string"))
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn strings(values: &[String]) -> Value {
    json::array(values.iter().cloned().map(json::string).collect())
}

fn v3(value: [f32; 3]) -> Value {
    json::array(vec![
        f32_value(value[0]),
        f32_value(value[1]),
        f32_value(value[2]),
    ])
}

fn v4(value: [f32; 4]) -> Value {
    json::array(vec![
        f32_value(value[0]),
        f32_value(value[1]),
        f32_value(value[2]),
        f32_value(value[3]),
    ])
}

fn f32_value(value: f32) -> Value {
    json::float(f64::from(value))
}

fn count(value: u64) -> Value {
    json::int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn vec3_of(value: genos_scene::Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

/// Width/height as the `f32` the view matrix takes.
///
/// A non-finite, non-positive, or out-of-range ratio is rejected.
fn narrow_aspect(value: f64) -> Option<f32> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let parsed = format!("{value}").parse::<f32>().ok()?;
    if parsed.is_finite() && parsed > 0.0 {
        Some(parsed)
    } else {
        None
    }
}
