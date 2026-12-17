//! What the editor's mesh viewer reads from the open documents: a revision to
//! poll and a snapshot to draw. Nothing here edits a document.
//!
//! A document is a native mesh, a mesh asset (its parts are native meshes), or
//! a mesh-workbench workspace the program opened. A native mesh keeps its seams
//! and an asset gathers its parts; a workspace is read from its `project.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use genos_meshasset::Map;
use genos_meshcheck::Model;
use crate::placed::{narrow, narrow_one};
use genos_scene::{
    discover_sibling_maps, MeshSnapshot, SnapshotBone, SnapshotCheck, SnapshotCheckpoint, SnapshotCorrective,
    SnapshotClip, SnapshotPose, SnapshotSlot, SnapshotTexture,
};

use crate::mesh_documents::tools::{ASSETS, NATIVE, OPEN};

static OPENED_FILES: std::sync::Mutex<BTreeMap<String, PathBuf>> = std::sync::Mutex::new(BTreeMap::new());

pub(crate) fn project_root(file: Option<&Path>) -> PathBuf {
    let owner = file.and_then(|file| {
        file.ancestors().find(|dir| DOCUMENT_ROOTS.iter().any(|top| dir.ends_with(top))).and_then(Path::parent)
    });
    if let Some(root) = owner {
        return root.to_owned();
    }
    std::env::current_dir().ok().filter(|dir| dir.join("assets").is_dir()).unwrap_or_else(genos_scene_lib::repo_root)
}

pub(crate) fn document_root(name: &str) -> PathBuf {
    project_root(lock(&OPENED_FILES).get(name).map(PathBuf::as_path))
}

/// One document revision's rig and clip-set clips, for playing a clip the
/// document does not hold itself. Rebuilt when the document or its revision changes.
/// Rest translations, rotations and scales per runtime slot, as `PoseSource` reads them.
type Rest = (Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<[f32; 3]>);

struct Shared {
    name: String,
    revision: u64,
    rig: crate::rig_bridge::Rig,
    clips: Vec<genos_load::Clip>,
    /// The document's own clips then its clip sets' (own first wins a name), for the animator.
    all: Vec<genos_load::Clip>,
    rest: Rest,
    animator: Option<Result<(genos_scene::animator::Animator, u32), String>>,
    /// The options the viewer chose over the document's (slot to option).
    worn: BTreeMap<String, String>,
}

static SHARED: std::sync::Mutex<BTreeMap<String, Shared>> = std::sync::Mutex::new(BTreeMap::new());
/// Animator parameters set over MCP, by document; kept across rebuilds.
static ANIM_PARAMS: std::sync::Mutex<BTreeMap<String, BTreeMap<String, f32>>> = std::sync::Mutex::new(BTreeMap::new());
/// The viewer's test ground per document (animation plan stage 6): kind and its sizes.
static ANIM_GROUND: std::sync::Mutex<BTreeMap<String, (String, f32, f32)>> = std::sync::Mutex::new(BTreeMap::new());
/// The program's animation settings (`Scene.animation`), copied in each frame; the animators read the joint-limit clamp from it.
static ANIM_SETTINGS: std::sync::Mutex<Option<genos_scene::AnimationSettings>> = std::sync::Mutex::new(None);

/// Copy the program's animation settings for the viewer's animators.
pub fn set_animation_settings(settings: genos_scene::AnimationSettings) {
    *lock(&ANIM_SETTINGS) = Some(settings);
}

/// The animation settings the viewer's animators use: the program's, or the High row.
pub(crate) fn animation_settings() -> genos_scene::AnimationSettings {
    lock(&ANIM_SETTINGS).unwrap_or_else(|| genos_scene::AnimationSettings::preset(genos_scene::AnimQuality::High))
}

/// The yaw (degrees, + left) the viewer turned each document's body by after its turns in place.
static BODY_YAW: std::sync::Mutex<BTreeMap<String, f32>> = std::sync::Mutex::new(BTreeMap::new());

/// The test ground: `flat`; `slope` rising forward (+z) by `a` degrees;
/// `step` of height `a` under the left side (+x); `stairs` of rise `a` and run `b` going forward.
fn test_ground(kind: &str, a: f32, b: f32) -> Option<genos_scene::animator::Ground> {
    match kind {
        "slope" => Some(std::sync::Arc::new(move |_x: f32, z: f32| Some(z * a.to_radians().tan()))),
        "step" => Some(std::sync::Arc::new(move |x: f32, _z: f32| Some(if x > 0.0 { a } else { 0.0 }))),
        "stairs" if b > 0.0 => Some(std::sync::Arc::new(move |_x: f32, z: f32| Some((z / b).floor().max(0.0) * a))),
        _ => None,
    }
}

/// The clip name the viewer lists for a document's animator (`.anim`).
pub use genos_scene::ANIMATOR_CLIP;

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The names of every open document, whatever its kind.
#[must_use]
pub fn view_names() -> Vec<String> {
    let mut names = Vec::new();
    if let Some(open) = lock(&OPEN).as_ref() {
        names.extend(open.names());
    }
    if let Some(native) = lock(&NATIVE).as_ref() {
        names.extend(native.names());
    }
    if let Some(assets) = lock(&ASSETS).as_ref() {
        names.extend(assets.names());
    }
    names
}

/// The revision of the open document `name`, or `None` when none is open by that name.
#[must_use]
pub fn view_revision(name: &str) -> Option<u64> {
    revision(name, crate::weapon_finish::epoch())
}

/// GPU finishes update draw parameters without invalidating mesh geometry.
#[must_use]
pub fn gpu_revision(name: &str) -> Option<u64> {
    revision(name, 0)
}

fn revision(name: &str, finish_epoch: u64) -> Option<u64> {
    // A change to the joint-limit draw or to a skeleton's limits reads the document again.
    let native = lock(&NATIVE).as_ref().filter(|store| store.holds(name)).map(|store| store.revision(name).ok().map(|r| r.wrapping_add(crate::limit_view::epoch()).wrapping_add(finish_epoch)));
    if let Some(found) = native {
        return found;
    }
    let assets = lock(&ASSETS).as_ref().filter(|store| store.holds(name)).map(|store| store.revision(name).ok());
    if let Some(found) = assets {
        return found;
    }
    lock(&OPEN).as_ref().and_then(|open| open.revision(name).ok())
}

/// The open document `name` as the viewer draws it.
///
/// # Errors
/// No document is open by that name, a part of an asset is not an open native
/// mesh, or a workspace's `project.json` does not read.
pub fn view_snapshot(name: &str) -> Result<MeshSnapshot, String> {
    snapshot_with_finish(name, Some(crate::weapon_finish::epoch()))
}

/// Keep the original texture paths for the GPU's resident finish layers.
///
/// # Errors
/// As for [`view_snapshot`].
pub fn gpu_snapshot(name: &str) -> Result<MeshSnapshot, String> {
    snapshot_with_finish(name, None)
}

/// Run authoring checks on a private copy, only for the revision requested.
///
/// # Errors
/// The document closed or changed before its model could be copied.
pub fn gpu_checks(name: &str, revision: u64) -> Result<Vec<SnapshotCheck>, String> {
    let model = {
        let native = lock(&NATIVE);
        let store = native.as_ref().ok_or("no native store")?;
        if store.revision(name)?.wrapping_add(crate::limit_view::epoch()) != revision {
            return Err(format!("{name} changed before validation"));
        }
        store.value(name)?.model.clone()
    };
    Ok(checks(&[(model, Vec::new())]))
}

/// Both open editor documents and game files pass through here. Only the
/// editor tracks a selection for its joint overlays.
pub(crate) fn native_snapshot(
    mesh: &genos_meshkernel::Mesh,
    name: &str,
    revision: u64,
    anchor: Option<&Path>,
    editor: bool,
) -> MeshSnapshot {
    let mut snapshot = MeshSnapshot { name: name.into(), kind: "native".into(), revision, ..MeshSnapshot::default() };
    if editor && crate::limit_view::wanted(name) {
        let rest = BTreeMap::new();
        snapshot.limit_lines = crate::limit_view::lines_for(name, mesh, &genos_meshkernel::limit_draw::mesh_joints(mesh, &rest, &rest));
    }
    let faces = add(&mut snapshot, &mesh.model, &mesh.seams());
    let root = project_root(anchor);
    dress(&mut snapshot, mesh, &faces, anchor, &root);
    let (held, problems) = crate::held::dress_options(&mut snapshot, editor.then_some(name), mesh, &root);
    if editor {
        crate::weapon_view::dress(&mut snapshot, name, mesh, &root);
    }
    if held > 0 || !problems.is_empty() {
        let detail = if problems.is_empty() { format!("{held} held by socket") } else { problems.join("; ") };
        snapshot.checks.push(SnapshotCheck { name: "held".into(), ok: problems.is_empty(), detail });
    }
    snapshot
}

fn snapshot_with_finish(name: &str, cpu_finish: Option<u64>) -> Result<MeshSnapshot, String> {
    let mut snapshot = MeshSnapshot { name: name.to_owned(), ..MeshSnapshot::default() };
    let mut models: Vec<(Model, Vec<[u64; 2]>)> = Vec::new();
    // Each lookup below ends its lock before the next begins: an asset reads
    // the native store while it holds the asset store.
    let native_has = lock(&NATIVE).as_ref().is_some_and(|store| store.holds(name));
    let assets_has = !native_has && lock(&ASSETS).as_ref().is_some_and(|store| store.holds(name));
    if native_has {
        // Leave the document available to the editor during image decode and validation.
        let (mesh, rev, anchor) = {
            let native = lock(&NATIVE);
            let store = native.as_ref().ok_or("no native store")?;
            (store.value(name)?.clone(), store.revision(name)?, lock(&OPENED_FILES).get(name).cloned())
        };
        let revision = rev.wrapping_add(crate::limit_view::epoch()).wrapping_add(cpu_finish.unwrap_or_default());
        let _finish = cpu_finish.map(|_| crate::weapon_finish::scope(name));
        let mut ready = native_snapshot(&mesh, name, revision, anchor.as_deref(), true);
        if cpu_finish.is_some() {
            ready.checks.extend(checks(&[(mesh.model, Vec::new())]));
        }
        return Ok(ready);
    } else if assets_has {
        // The same order `run` takes them in.
        let native = lock(&NATIVE);
        let assets = lock(&ASSETS);
        let store = assets.as_ref().ok_or("no asset store")?;
        let asset = store.value(name)?;
        snapshot.kind = "asset".into();
        snapshot.revision = store.revision(name)?;
        let mut part_uvs: Vec<Vec<[f32; 2]>> = Vec::new();
        let mut all_uvs_present = !asset.parts.is_empty();
        for part in &asset.parts {
            let mesh = native
                .as_ref()
                .filter(|held| held.holds(&part.mesh))
                .map(|held| held.value(&part.mesh))
                .transpose()?
                .ok_or_else(|| format!("{name}'s part {} draws {}, which is not an open native mesh", part.name, part.mesh))?;
            if let Some(slot) = asset.slots.iter().find(|s| s.name == part.slot) {
                apply_asset_slot_maps(&mut snapshot, slot);
            }
            if snapshot.texture.is_none() {
                if let Some(path) = mesh.texture.as_deref() {
                    snapshot.texture = texture(path);
                }
            }
            if let Some(uvs) = collect_model_uvs(&mesh.model) {
                part_uvs.extend(uvs);
            } else {
                all_uvs_present = false;
            }
            models.push((mesh.model.clone(), mesh.seams()));
        }
        fill_missing_siblings(&mut snapshot, None);
        if all_uvs_present && has_any_map(&snapshot) {
            snapshot.face_uvs = part_uvs;
        }
    } else {
        let open = lock(&OPEN);
        let open = open.as_ref().filter(|held| held.names().iter().any(|n| n == name)).ok_or_else(|| format!("{name} is not an open mesh document"))?;
        snapshot.kind = "workbench".into();
        snapshot.revision = open.revision(name)?;
        let dir = open.directory(name).ok_or_else(|| format!("{name}: this program cannot say where the workspace is"))?;
        models.push((genos_meshcheck::load(&dir)?, Vec::new()));
    }
    for (model, seams) in &models {
        add(&mut snapshot, model, seams);
    }
    snapshot.checks = checks(&models);
    Ok(snapshot)
}

fn index(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// Append `model`: its vertices, faces, seams, bones and each vertex's
/// heaviest influence. Returns where each face id landed in `faces`.
fn add(snapshot: &mut MeshSnapshot, model: &Model, seams: &[[u64; 2]]) -> BTreeMap<u64, u32> {
    let mut placed = BTreeMap::new();
    let base = snapshot.positions.len();
    let mut at: BTreeMap<u64, u32> = BTreeMap::new();
    for (id, point) in &model.vertices {
        at.insert(*id, index(snapshot.positions.len()));
        snapshot.positions.push(narrow(*point));
        snapshot.weights.push(None);
        snapshot.skin_influences.push(([0; 4], [0.0; 4]));
    }
    if model.has_bone_correctives() {
        snapshot.has_correctives = true;
    }
    for (face_id, corners) in &model.faces {
        let face: Vec<u32> = corners.iter().filter_map(|id| at.get(id).copied()).collect();
        if face.len() == corners.len() && face.len() >= 3 {
            placed.insert(*face_id, index(snapshot.faces.len()));
            snapshot.faces.push(face);
        }
    }
    for [a, b] in seams {
        if let (Some(a), Some(b)) = (at.get(a), at.get(b)) {
            snapshot.seams.push([*a, *b]);
        }
    }
    let first_bone = snapshot.bones.len();
    for bone in &model.bones {
        let parent = bone
            .parent
            .as_ref()
            .and_then(|parent| model.bones.iter().position(|other| &other.name == parent))
            .map(|found| index(first_bone + found));
        snapshot.bones.push(SnapshotBone { name: bone.name.clone(), head: narrow(bone.position), tail: bone.tail.map(narrow), parent });
    }
    let bone_idx: BTreeMap<&str, usize> = model
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), first_bone + i))
        .collect();
    for shape in &model.correctives {
        let Some(driver) = shape.bone() else { continue };
        let Some(&bone) = bone_idx.get(driver.bone.as_str()) else { continue };
        let parent = model
            .bones
            .iter()
            .find(|b| b.name == driver.bone)
            .and_then(|b| b.parent.as_deref())
            .and_then(|p| bone_idx.get(p))
            .map(|&p| index(p));
        let deltas = shape.deltas.iter().filter_map(|(id, d)| at.get(id).map(|&slot| (slot, narrow(*d)))).collect();
        snapshot.bone_correctives.push(SnapshotCorrective {
            bone: index(bone),
            parent,
            axis: narrow(driver.axis),
            trigger_deg: narrow_one(driver.trigger_deg),
            falloff_deg: narrow_one(driver.falloff_deg),
            deltas,
        });
    }
    for (vertex, influences) in &model.weights {
        let Some(slot) = at.get(vertex).map(|found| *found as usize).filter(|found| *found >= base) else {
            continue;
        };
        let mut sorted: Vec<(usize, f64)> = influences
            .iter()
            .filter_map(|item| bone_idx.get(item.bone.as_str()).map(|&found| (found, item.weight)))
            .filter(|(_, w)| *w > 0.0)
            .collect();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if let Some(&(found, weight)) = sorted.first() {
            snapshot.weights[slot] = Some((index(found), narrow_one(weight)));
        }
        let mut joints = [0_u16; 4];
        let mut weights = [0.0_f32; 4];
        let mut sum = 0.0_f64;
        for (k, &(found, w)) in sorted.iter().take(4).enumerate() {
            joints[k] = u16::try_from(found).unwrap_or(u16::MAX);
            weights[k] = narrow_one(w);
            sum += w;
        }
        if sum > 1e-9 {
            let inv = narrow_one(1.0 / sum);
            for w in &mut weights {
                *w *= inv;
            }
        }
        snapshot.skin_influences[slot] = (joints, weights);
    }
    placed
}

/// What a native document adds to its faces: part colours, the texture and
/// its UVs, the clothing slots with each alternative's faces, and the clips.
/// `faces` is where `add` put each face id.
fn dress(
    snapshot: &mut MeshSnapshot,
    mesh: &genos_meshkernel::Mesh,
    faces: &BTreeMap<u64, u32>,
    file_anchor: Option<&Path>,
    root: &Path,
) {
    let colours = mesh.face_colors();
    snapshot.face_colors = faces.keys().map(|id| colours.get(id).copied().map(narrow)).collect();
    snapshot.texture = mesh.texture.as_deref().and_then(|path| texture(&root.join(path).to_string_lossy()));
    fill_missing_siblings(snapshot, file_anchor);
    let corner_uvs: Vec<Option<Vec<[f32; 2]>>> = faces
        .keys()
        .map(|id| {
            let corners = mesh.model.faces.get(id)?;
            let mapped = mesh.model.uvs.get(id)?;
            corners.iter().map(|v| mapped.get(v).map(|uv| [narrow_one(uv[0]), narrow_one(uv[1])])).collect()
        })
        .collect();
    let part_sets = part_map_sets(snapshot, mesh, faces, &corner_uvs, root);
    let own = has_any_map(snapshot) && corner_uvs.iter().all(Option::is_some);
    if !own {
        snapshot.texture = None;
        snapshot.normal_map = None;
        snapshot.ao_map = None;
        snapshot.roughness_map = None;
        snapshot.metallic_map = None;
    }
    if own || part_sets.iter().any(|set| *set > 0) {
        // A face of no textured set draws in its part colour.
        snapshot.face_uvs = corner_uvs
            .into_iter()
            .zip(&part_sets)
            .map(|(uv, set)| if own || *set > 0 { uv.unwrap_or_default() } else { Vec::new() })
            .collect();
    }
    if part_sets.iter().any(|set| *set > 0) {
        snapshot.face_maps = part_sets;
    }
    let mut slots: Vec<&genos_meshkernel::layers::Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        let mut regions = slot.all_parts();
        for region in slot.options.iter().chain(slot.none.iter()).flat_map(|o| o.hides.iter()) {
            if !regions.contains(region) {
                regions.push(region.clone());
            }
        }
        for part in &regions {
            let Ok(held) = mesh.part_vertices(part, true) else { continue };
            let inside: Vec<u32> = faces
                .iter()
                .filter(|(id, _)| mesh.model.faces.get(id).is_some_and(|corners| corners.iter().all(|v| held.contains(v))))
                .map(|(_, at)| *at)
                .collect();
            snapshot.part_faces.insert(part.clone(), inside);
        }
        snapshot.slots.push(SnapshotSlot {
            name: slot.name.clone(),
            order: slot.order,
            options: slot.options.iter().map(|o| o.name.clone()).collect(),
            option_parts: slot.options.iter().map(|o| o.parts().to_vec()).collect(),
            optional: slot.optional,
            active: slot.active.clone(),
            option_hides: slot.options.iter().map(|o| o.hides.clone()).collect(),
            option_shapes: slot.options.iter().map(|o| o.shapes.iter().map(|(s, w)| (s.clone(), narrow_one(*w))).collect()).collect(),
            option_notes: vec![String::new(); slot.options.len()],
            none_hides: slot.none.as_ref().map(|n| n.hides.clone()).unwrap_or_default(),
            none_shapes: slot.none.as_ref().map(|n| n.shapes.iter().map(|(s, w)| (s.clone(), narrow_one(*w))).collect()).unwrap_or_default(),
        });
    }
    // A native document is the only model in its snapshot: vertex `i` in id order is position `i`.
    let at: BTreeMap<u64, u32> = mesh.model.vertices.keys().enumerate().map(|(i, id)| (*id, index(i))).collect();
    for shape in mesh.model.correctives.iter().filter(|c| c.is_slot_shape()) {
        let offsets = shape.deltas.iter().filter_map(|(id, d)| at.get(id).map(|i| (*i, narrow(*d)))).collect();
        snapshot.slot_shapes.insert(shape.name.clone(), offsets);
    }
    snapshot.clips = mesh
        .clips()
        .into_iter()
        .map(|clip| SnapshotClip { name: clip.name.clone(), duration: narrow_one(clip.duration) })
        .collect();
    if mesh.links.anim.is_some() {
        snapshot.clips.insert(0, SnapshotClip { name: ANIMATOR_CLIP.to_owned(), duration: 0.0 });
    }
    // The clip sets the document opts in to play too; its own clip wins a name.
    for (_, clip) in crate::rig_bridge::shared_clips(mesh, root).0 {
        if !snapshot.clips.iter().any(|c| c.name == clip.name) {
            snapshot.clips.push(SnapshotClip { name: clip.name.clone(), duration: narrow_one(clip.duration) });
        }
    }
    let mut made: Vec<_> = mesh.checkpoints.iter().collect();
    made.sort_by_key(|(_, point)| point.order);
    snapshot.checkpoints = made
        .into_iter()
        .map(|(name, point)| SnapshotCheckpoint {
            name: name.clone(),
            note: point.note.clone(),
            current: mesh.current_checkpoint.as_ref() == Some(name),
            kept: point.mesh.is_some(),
        })
        .collect();
}

/// The map set of each face (in `faces` order) from the document's part
/// textures (`set_texture` with `part`): each texture with the normal and
/// ORM maps beside it becomes one entry of `held_maps`, and its faces read
/// it. A texture some of whose faces have no UVs, or that does not load,
/// is left out: those faces read set 0.
fn part_map_sets(
    snapshot: &mut MeshSnapshot,
    mesh: &genos_meshkernel::Mesh,
    faces: &BTreeMap<u64, u32>,
    corner_uvs: &[Option<Vec<[f32; 2]>>],
    root: &Path,
) -> Vec<u16> {
    let by_face = mesh.face_part_textures();
    let mut sets = vec![0_u16; faces.len()];
    if by_face.is_empty() {
        return sets;
    }
    let mut paths: Vec<&String> = by_face.values().collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        let at: Vec<usize> = faces.keys().enumerate().filter(|(_, id)| by_face.get(id) == Some(path)).map(|(i, _)| i).collect();
        if at.iter().any(|i| corner_uvs.get(*i).is_none_or(Option::is_none)) {
            continue;
        }
        let file = root.join(path);
        let maps = maps_beside(&file, None, PART_TEXTURE);
        if !maps.any() {
            continue;
        }
        snapshot.held_maps.push(maps);
        let set = u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX);
        for i in at {
            sets[i] = set;
        }
    }
    sets
}

/// The longest side the viewer keeps of a part texture: a character's
/// atlases each hold a few parts, and a close-up of the face or a glove
/// needs the full 2048.
const PART_TEXTURE: u32 = 2048;

/// The longest side the viewer keeps of a texture: its picture is at most
/// 800 pixels across, so a larger image only costs memory.
const VIEW_TEXTURE: u32 = 1024;
/// The longest side the viewer keeps of a held mesh's map: an attachment
/// is a small part of the picture.
pub(crate) const HELD_TEXTURE: u32 = 512;
fn has_any_map(snapshot: &MeshSnapshot) -> bool {
    snapshot.texture.is_some()
        || snapshot.normal_map.is_some()
        || snapshot.ao_map.is_some()
        || snapshot.roughness_map.is_some()
        || snapshot.metallic_map.is_some()
}

fn collect_model_uvs(model: &Model) -> Option<Vec<Vec<[f32; 2]>>> {
    model
        .faces
        .iter()
        .filter(|(_, corners)| corners.len() >= 3)
        .map(|(id, corners)| {
            let mapped = model.uvs.get(id)?;
            corners.iter().map(|v| mapped.get(v).map(|uv| [narrow_one(uv[0]), narrow_one(uv[1])])).collect()
        })
        .collect()
}

fn apply_asset_slot_maps(snapshot: &mut MeshSnapshot, slot: &genos_meshasset::Slot) {
    let load_map = |kind: Map| slot.maps.get(&kind).and_then(|p| resolve_asset_texture(p));
    if snapshot.texture.is_none() {
        snapshot.texture = load_map(Map::Albedo);
    }
    if snapshot.normal_map.is_none() {
        snapshot.normal_map = load_map(Map::Normal);
    }
    if snapshot.ao_map.is_none() {
        snapshot.ao_map = load_map(Map::Occlusion);
    }
    if snapshot.roughness_map.is_none() {
        snapshot.roughness_map = load_map(Map::Roughness);
    }
    if snapshot.metallic_map.is_none() {
        snapshot.metallic_map = load_map(Map::Metallic);
    }
    if let Some(orm) = load_map(Map::Orm) {
        if snapshot.ao_map.is_none() {
            snapshot.ao_map = Some(extract_channel(&orm, 0));
        }
        if snapshot.roughness_map.is_none() {
            snapshot.roughness_map = Some(extract_channel(&orm, 1));
        }
        if snapshot.metallic_map.is_none() {
            snapshot.metallic_map = Some(extract_channel(&orm, 2));
        }
    }
    if let Some(mr) = load_map(Map::MetallicRoughness) {
        if snapshot.roughness_map.is_none() {
            snapshot.roughness_map = Some(extract_channel(&mr, 1));
        }
        if snapshot.metallic_map.is_none() {
            snapshot.metallic_map = Some(extract_channel(&mr, 2));
        }
    }
    if !slot.tints.is_empty() {
        if let Some(mask) = load_map(Map::TintMask) {
            tint_albedo(snapshot, &mask, &slot.tints);
        }
    }
}

/// Recolour the albedo through the build's tint mask by the slot's tints.
/// A mask of another size than the albedo is left out.
fn tint_albedo(snapshot: &mut MeshSnapshot, mask: &SnapshotTexture, tints: &[[f64; 3]]) {
    let Some(base) = snapshot.texture.as_deref() else {
        return;
    };
    if base.width != mask.width || base.height != mask.height {
        return;
    }
    let mut rgba = base.rgba.clone();
    if genos_meshasset::apply_tint(&mut rgba, &mask.rgba, tints).is_ok() {
        snapshot.texture = Some(Arc::new(SnapshotTexture { path: base.path.clone(), width: base.width, height: base.height, rgba }));
    }
}

fn resolve_asset_texture(path: &str) -> Option<Arc<SnapshotTexture>> {
    if let Some(tex) = texture(path) {
        return Some(tex);
    }
    let full = genos_scene_lib::repo_root().join(path);
    texture(&full.to_string_lossy())
}

pub(crate) fn extract_channel(source: &SnapshotTexture, channel: usize) -> Arc<SnapshotTexture> {
    let mut rgba = Vec::with_capacity(source.rgba.len());
    for px in source.rgba.as_chunks::<4>().0 {
        let v = px[channel.min(3)];
        rgba.extend_from_slice(&[v, v, v, 255]);
    }
    Arc::new(SnapshotTexture {
        path: String::new(),
        width: source.width,
        height: source.height,
        rgba,
    })
}

/// The maps of the mesh document at `document` (its own `texture`, else
/// `<stem>_albedo.png`, and the normal and ORM maps beside it), each at most
/// `longest` pixels on a side.
pub(crate) fn maps_beside(document: &Path, texture: Option<&str>, longest: u32) -> genos_scene::SnapshotMaps {
    let at = |path: &Path| texture_at(&path.to_string_lossy(), longest);
    let siblings = discover_sibling_maps(document);
    let albedo = texture.and_then(|path| {
        let local = document.parent()?.join(path);
        Some(if local.is_file() { local } else { project_root(Some(document)).join(path) })
    }).filter(|p| p.is_file()).or(siblings.albedo);
    if let Some((colour, roughness, metallic)) = albedo.as_deref().and_then(|a| crate::weapon_finish::maps(a, longest)) {
        let orm = siblings.orm.as_deref().and_then(at);
        let ao_map = orm.as_deref().map(|o| extract_channel(o, 0));
        return genos_scene::SnapshotMaps { texture: Some(colour), normal_map: siblings.normal.as_deref().and_then(at), ao_map, roughness_map: Some(roughness), metallic_map: Some(metallic) };
    }
    let (texture, normal_map, orm) = crate::native_mesh::textures::together(
        || albedo.as_deref().and_then(at), || siblings.normal.as_deref().and_then(at), || siblings.orm.as_deref().and_then(at),
    );
    genos_scene::SnapshotMaps {
        texture, normal_map,
        ao_map: siblings.ao.as_deref().and_then(at).or_else(|| orm.as_deref().map(|o| extract_channel(o, 0))),
        roughness_map: siblings.roughness.as_deref().and_then(at).or_else(|| orm.as_deref().map(|o| extract_channel(o, 1))),
        metallic_map: siblings.metallic.as_deref().and_then(at).or_else(|| orm.as_deref().map(|o| extract_channel(o, 2))),
    }
}

fn fill_missing_siblings(snapshot: &mut MeshSnapshot, file_anchor: Option<&Path>) {
    let mut anchors: Vec<PathBuf> = Vec::new();
    if let Some(tex) = snapshot.texture.as_deref().filter(|t| !t.path.is_empty()) {
        anchors.push(PathBuf::from(&tex.path));
    }
    if let Some(anchor) = file_anchor {
        anchors.push(anchor.to_path_buf());
    }
    for anchor in anchors {
        let siblings = discover_sibling_maps(&anchor);
        if snapshot.texture.is_none() {
            if let Some(path) = &siblings.albedo {
                snapshot.texture = texture(&path.to_string_lossy());
            }
        }
        if snapshot.normal_map.is_none() {
            if let Some(path) = siblings.normal {
                snapshot.normal_map = texture(&path.to_string_lossy());
            }
        }
        if snapshot.ao_map.is_none() {
            if let Some(path) = siblings.ao {
                snapshot.ao_map = texture(&path.to_string_lossy());
            }
        }
        if snapshot.roughness_map.is_none() {
            if let Some(path) = siblings.roughness {
                snapshot.roughness_map = texture(&path.to_string_lossy());
            }
        }
        if snapshot.metallic_map.is_none() {
            if let Some(path) = siblings.metallic {
                snapshot.metallic_map = texture(&path.to_string_lossy());
            }
        }
        if let Some((colour, roughness, metallic)) = siblings.albedo.as_deref().and_then(|a| crate::weapon_finish::maps(a, VIEW_TEXTURE)) {
            (snapshot.texture, snapshot.roughness_map, snapshot.metallic_map) = (Some(colour), Some(roughness), Some(metallic));
        }
        if let Some(orm) = siblings.orm.and_then(|path| texture(&path.to_string_lossy())) {
            if snapshot.ao_map.is_none() {
                snapshot.ao_map = Some(extract_channel(&orm, 0));
            }
            if snapshot.roughness_map.is_none() {
                snapshot.roughness_map = Some(extract_channel(&orm, 1));
            }
            if snapshot.metallic_map.is_none() {
                snapshot.metallic_map = Some(extract_channel(&orm, 2));
            }
        }
    }
}

fn texture(path: &str) -> Option<Arc<SnapshotTexture>> {
    texture_at(path, VIEW_TEXTURE)
}


pub(crate) use crate::native_mesh::textures::texture_at;

/// The document's animator, built on first use from its `.anim` and its
/// skeleton's bone groups, with the parameters MCP set; ticked on the sim
/// tick up to `time` seconds. A time before the last tick starts it over.
fn animator_pose(shared: &mut Shared, mesh: &genos_meshkernel::Mesh, time: f32) -> Result<Vec<genos_scene::JointTransform>, String> {
    use genos_scene::animator::{Animator, AnimatorDef};
    let target = genos_math::f32_from_f64(f64::from(time.max(0.0)) * f64::from(genos_scene::SIM_HZ));
    // A clamped whole number of ticks, read back as an integer without a lossy cast.
    let target: u32 = if target.is_finite() { format!("{:.0}", target.floor().clamp(0.0, 4.0e9)).parse().unwrap_or(0) } else { 0 };
    let restart = !matches!(&shared.animator, Some(Ok((_, last))) if *last <= target);
    if restart {
        let root = document_root(&shared.name);
        let built = (|| -> Result<(Animator, u32), String> {
            let anim = mesh.links.anim.as_ref().ok_or("the document names no animator (set_anim)")?;
            let text = std::fs::read_to_string(root.join(&anim.path)).map_err(|e| format!("{}: {e}", anim.path))?;
            let names: Vec<String> = shared.all.iter().map(|c| c.name.clone()).collect();
            let def = AnimatorDef::parse(&text, &names).map_err(|e| format!("{}: {e}", anim.path))?;
            let skeleton = match &mesh.links.skeleton {
                Some(sk) => {
                    let text = std::fs::read_to_string(root.join(&sk.path)).map_err(|e| format!("{}: {e}", sk.path))?;
                    Some(genos_assets::anim::Skeleton::from_json(&genos_mcp::json::parse(&text)?)?)
                }
                None => None,
            };
            let groups = skeleton.as_ref().map(|s| s.groups.clone()).unwrap_or_default();
            let joints: Vec<String> = shared.rig.skeleton.joints().iter().map(|j| j.name.clone()).collect();
            let mut animator = Animator::bind(def, &joints, &groups, animation_settings())?;
            animator.set_skeleton(shared.rig.skeleton.clone());
            // The skeleton's ranges of motion and share rules: the clamp, the look's chain and the probe.
            if let Some(skeleton) = &skeleton {
                animator.set_limits(crate::rig_bridge::limits_of(skeleton, &joints));
            }
            // The sockets with what the character wears: the outermost worn layer that gives one wins.
            // A surface socket is skinned by its anchor's bones, at its worn rest place.
            for socket in &genos_meshkernel::layers::resolved_sockets(mesh, &shared.worn) {
                let bones: Vec<(String, f64)> = match &socket.surface {
                    Some(anchor) => genos_meshkernel::surface_socket::binding(mesh, anchor),
                    None => socket.bone.iter().map(|b| (b.clone(), 1.0)).collect(),
                };
                let binding: Vec<(usize, genos_scene::Vec3, f32)> = bones
                    .iter()
                    .filter_map(|(name, w)| {
                        let (&slot, bone) = (shared.rig.slot.get(name)?, mesh.model.bones.iter().find(|b| &b.name == name)?);
                        let at = |k: usize| genos_math::f32_from_f64(socket.position[k] - bone.position[k]);
                        Some((slot, genos_scene::Vec3::new(at(0), at(1), at(2)), genos_math::f32_from_f64(*w)))
                    })
                    .collect();
                animator.set_socket_skinned(&socket.name, binding);
            }
            // The clips' named curves (the feet's plant curves), by the clip's place in the source.
            for (clip, curve, keys) in crate::rig_bridge::clip_curves(mesh, &root, &shared.worn) {
                if let Some(at) = shared.all.iter().position(|c| c.name == clip).and_then(|i| u16::try_from(i).ok()) {
                    animator.set_curve(at, &curve, keys);
                }
            }
            // The held weapon's own sockets (its foregrip), on the bone that holds it.
            for held in crate::held::held_meshes(mesh, &root).0 {
                if crate::held::worn(&shared.name, mesh, &held.slot).as_deref() != Some(held.option.as_str()) {
                    continue;
                }
                let Some(&slot) = shared.rig.slot.get(&held.bone) else { continue };
                for (socket, offset) in held.sockets() {
                    animator.set_socket(&socket, slot, offset);
                }
                // The weapon's carry picks the carry layer (`hands.carry` in its `.weapon` file):
                // a long gun two-handed across the body, a handgun in the right hand at the side.
                // The viewer's own parameters, set below, still win.
                let key = held.mesh.links.key.as_ref().map(|k| k.as_str().to_owned());
                if let Some(mech) = key.filter(|_| held.slot == crate::held::HOLD_SOCKET).and_then(|k| crate::held_weapon::mechanism_for(&root, &k)) {
                    for (k, v) in mech.hands.carry.params() {
                        let _ = animator.set(k, v);
                    }
                }
            }
            for (k, v) in lock(&ANIM_PARAMS).get(&shared.name).into_iter().flatten() {
                let _ = animator.set(k, *v);
            }
            Ok((animator, 0))
        })();
        if built.is_ok() {
            // The held weapon's mechanism and hand actions start over with the animator.
            crate::held_weapon::begin(&shared.name, mesh, &shared.rig, &shared.worn);
        }
        shared.animator = Some(built);
    }
    let source = genos_scene::PoseSource { clips: &shared.all, rest_t: &shared.rest.0, rest_r: &shared.rest.1, rest_s: &shared.rest.2 };
    match shared.animator.as_mut() {
        Some(Ok((animator, last))) => {
            for (k, v) in lock(&ANIM_PARAMS).get(&shared.name).into_iter().flatten() {
                let _ = animator.set(k, *v);
            }
            let ground = lock(&ANIM_GROUND).get(&shared.name).and_then(|(k, a, b)| test_ground(k, *a, *b));
            animator.set_ground(ground);
            animator.set_clamp(animation_settings().limits);
            // The viewer's frame time: how far its clock moved since the last pose.
            let moved = if restart { 0 } else { target.saturating_sub(*last) };
            animator.set_frame_dt(genos_math::f32_from_f64(f64::from(moved) / f64::from(genos_scene::SIM_HZ)));
            // Catch up at most ten seconds of ticks in one call.
            let from = if restart { 0 } else { *last + 1 };
            if restart {
                lock(&BODY_YAW).remove(&shared.name);
            }
            let held = crate::held_weapon::driven(&shared.name);
            let step = 1.0 / f64::from(genos_scene::SIM_HZ);
            let mut frames = Vec::new();
            for tick in from.max(target.saturating_sub(600))..=target {
                if held {
                    crate::held_weapon::pre_tick(&shared.name, animator, step);
                }
                let _ = animator.tick(&source, genos_scene::AnimFrame { tick, distance_m: 1.0 });
                if held {
                    genos_scene::ik::world(&shared.rig.skeleton, animator.pose(), &mut frames);
                    crate::held_weapon::post_tick(&shared.name, &frames);
                }
                // The viewer is the host of a turn in place: it turns the body by the
                // finished turn's yaw and lowers the yaw error by as much.
                let yaw = animator.take_turn();
                if yaw != 0.0 {
                    *lock(&BODY_YAW).entry(shared.name.clone()).or_default() += yaw;
                    if let Some(turn) = &animator.def.turn {
                        let name = animator.def.params[turn.angle].clone();
                        let error = animator.params[turn.angle] - yaw;
                        lock(&ANIM_PARAMS).entry(shared.name.clone()).or_default().insert(name.clone(), error);
                        let _ = animator.set(&name, error);
                    }
                }
            }
            *last = target;
            let mut pose = animator.pose().to_vec();
            let yaw = lock(&BODY_YAW).get(&shared.name).copied().unwrap_or(0.0);
            if let (true, Some(root)) = (yaw != 0.0, pose.first_mut()) {
                let turn = genos_math::Quat::from_axis_angle(genos_math::Vec3::new(0.0, 1.0, 0.0), yaw.to_radians());
                let turned = genos_scene::attach::Frame::new(turn, genos_math::Vec3::ZERO).then(genos_scene::attach::Frame::new(root.rotation, root.translation));
                (root.rotation, root.translation) = (turned.rotation, turned.translation);
            }
            if held {
                genos_scene::ik::world(&shared.rig.skeleton, &pose, &mut frames);
                crate::held_weapon::settle(&shared.name, &frames);
            }
            Ok(pose)
        }
        Some(Err(e)) => Err(e.clone()),
        None => Err("no animator".into()),
    }
}

/// Set animator parameters for document `name` (they hold until changed) and
/// reply with every parameter, each layer's weight and target, and the states.
///
/// # Errors
/// A value is not finite, or the animator names no such parameter.
/// The viewer's animator sliders for document `name`: set parameter `set`
/// first when given, then each parameter's name, value, min and max. Empty
/// until the viewer has played the clip `animator`.
#[must_use]
pub fn view_anim(name: &str, set: Option<(&str, f32)>) -> Vec<(String, f32, f32, f32)> {
    let cache = lock(&SHARED);
    let Some(Some(Ok((animator, _)))) = cache.get(name).map(|c| c.animator.as_ref()) else { return Vec::new() };
    let def = &animator.def;
    if let Some((param, value)) = set {
        if let Some(i) = def.params.iter().position(|p| p == param) {
            let (lo, hi) = def.ranges[i];
            lock(&ANIM_PARAMS).entry(name.to_owned()).or_default().insert(param.to_owned(), value.clamp(lo, hi));
        }
    }
    let set_now = lock(&ANIM_PARAMS).get(name).cloned().unwrap_or_default();
    def.params
        .iter()
        .enumerate()
        .map(|(i, p)| (p.clone(), set_now.get(p).copied().unwrap_or(animator.params[i]), def.ranges[i].0, def.ranges[i].1))
        .collect()
}

pub fn anim_ground(name: &str, kind: &str, a: f32, b: f32) -> Result<(), String> {
    if !["flat", "slope", "step", "stairs"].contains(&kind) {
        return Err(format!("ground kind is flat, slope, step or stairs, not {kind}"));
    }
    lock(&ANIM_GROUND).insert(name.to_owned(), (kind.to_owned(), a, b));
    Ok(())
}

pub fn anim_params(name: &str, set: &BTreeMap<String, f32>) -> Result<genos_mcp::json::Value, String> {
    use genos_mcp::json::{array, float, object, string, Value};
    if let Some((k, v)) = set.iter().find(|(_, v)| !v.is_finite()) {
        return Err(format!("{k}: {v} is not finite"));
    }
    lock(&ANIM_PARAMS).entry(name.to_owned()).or_default().extend(set.iter().map(|(k, v)| (k.clone(), *v)));
    let cache = lock(&SHARED);
    let Some(Some(Ok((animator, tick)))) = cache.get(name).map(|c| c.animator.as_ref()) else {
        return Ok(object([("document", string(name)), ("playing", Value::Bool(false)), ("set", Value::Object(set.iter().map(|(k, v)| (k.clone(), float(f64::from(*v)))).collect()))]));
    };
    if let Some(k) = set.keys().find(|k| !animator.def.params.contains(k)) {
        return Err(format!("no parameter {k}; the parameters are {}", animator.def.params.join(", ")));
    }
    let params = animator.def.params.iter().map(|p| (p.clone(), float(f64::from(set.get(p).copied().unwrap_or_else(|| animator.params[animator.def.params.iter().position(|q| q == p).unwrap_or(0)]))))).collect();
    let layers = animator.layer_weights().into_iter().map(|(n, w, t)| object([("name", string(n)), ("weight", float(f64::from(w))), ("target", float(f64::from(t)))])).collect();
    let states = animator.states().into_iter().map(|(l, s)| object([("layer", string(l)), ("state", string(s))])).collect();
    let joints: Vec<String> = cache.get(name).map(|c| c.rig.skeleton.joints().iter().map(|j| j.name.clone()).collect()).unwrap_or_default();
    let past = animator
        .past_limits(&joints)
        .into_iter()
        .map(|p| object([("bone", string(p.bone)), ("asked_deg", float(f64::from(p.asked))), ("kept_deg", float(f64::from(p.kept)))]))
        .collect();
    let ik = animator.ik_misses().into_iter().map(|(n, m)| object([("name", string(n)), ("miss_m", if m.is_finite() { float(f64::from(m)) } else { Value::Null })])).collect();
    Ok(object([
        ("document", string(name)),
        ("playing", Value::Bool(true)),
        ("tick", genos_mcp::json::int(i64::from(*tick))),
        ("params", Value::Object(params)),
        ("layers", array(layers)),
        ("states", array(states)),
        ("ik", array(ik)),
        ("past_limits", array(past)),
        ("limits_clamp", Value::Bool(animation_settings().limits)),
        ("feet", {
            let (drop, misses) = animator.feet_state();
            object([("pelvis_offset_m", float(f64::from(drop))), ("miss_m", array(misses.into_iter().map(|m| if m.is_finite() { float(f64::from(m)) } else { Value::Null }).collect())), ("plant", array(animator.plants().iter().map(|p| float(f64::from(*p))).collect()))])
        }),
    ]))
}

/// A clip from one of the document's clip sets, played through the pose
/// runtime ([`crate::rig_bridge`]); the clip loops.
fn shared_pose(name: &str, revision: u64, mesh: &genos_meshkernel::Mesh, clip: &str, time: f32) -> Result<SnapshotPose, String> {
    let mut cache = lock(&SHARED);
    let worn = crate::held::wearing(name);
    if cache.get(name).is_none_or(|c| c.revision != revision || c.worn != worn) {
        let rig = crate::rig_bridge::Rig::from_mesh(mesh)?;
        let clips: Vec<genos_load::Clip> = crate::rig_bridge::shared_clips_worn(mesh, &document_root(name), &worn).0.iter().filter_map(|(_, c)| rig.clip_of(c).ok()).collect();
        let mut all: Vec<genos_load::Clip> = mesh.clips().into_iter().filter_map(|c| rig.clip_of(c).ok()).collect();
        for c in &clips {
            if !all.iter().any(|a| a.name == c.name) {
                all.push(c.clone());
            }
        }
        let rest_pose = rig.rest();
        let rest = (
            rest_pose.iter().map(|j| [j.translation.x, j.translation.y, j.translation.z]).collect(),
            rest_pose.iter().map(|j| [j.rotation.x, j.rotation.y, j.rotation.z, j.rotation.w]).collect(),
            rest_pose.iter().map(|j| [j.scale.x, j.scale.y, j.scale.z]).collect(),
        );
        cache.insert(name.to_owned(), Shared { name: name.to_owned(), revision, rig, clips, all, rest, animator: None, worn });
    }
    let shared = cache.get_mut(name).ok_or("no rig")?;
    let pose = if clip == ANIMATOR_CLIP {
        animator_pose(shared, mesh, time)?
    } else {
        let found = shared.clips.iter().find(|c| c.name == clip).ok_or_else(|| format!("there is no clip {clip:?} in {name} or its clip sets"))?;
        let at = if found.duration > 0.0 { time.rem_euclid(found.duration) } else { 0.0 };
        shared.rig.sample(found, at)?
    };
    let palette = shared.rig.palette(&pose)?;
    let limit_lines = crate::limit_view::lines_for(name, mesh, &crate::limit_view::joints_from_palette(mesh, &palette.dual_quats, &palette.heads));
    let bones = mesh
        .model
        .bones
        .iter()
        .enumerate()
        .map(|(i, bone)| SnapshotBone {
            name: bone.name.clone(),
            head: narrow(palette.heads[i]),
            tail: palette.tails[i].map(narrow),
            parent: bone.parent.as_ref().and_then(|p| mesh.model.bones.iter().position(|other| &other.name == p)).map(index),
        })
        .collect();
    let mut out = SnapshotPose { positions: Vec::new(), bones, bone_dual_quats: palette.dual_quats, limit_lines };
    crate::held_weapon::extend_pose(name, &mut out, clip == ANIMATOR_CLIP);
    Ok(out)
}

/// The open native document `name` posed by `clip` at `time` seconds (the
/// clip loops): vertices in the snapshot's order, bones in its order.
///
/// # Errors
/// `name` is not an open native document, or it has no clip `clip`.
pub fn view_pose(name: &str, clip: &str, time: f32) -> Result<SnapshotPose, String> {
    let native = lock(&NATIVE);
    let store = native.as_ref().filter(|store| store.holds(name)).ok_or_else(|| format!("{name} is not an open native mesh: only those play clips"))?;
    let mesh = store.value(name)?;
    if clip == crate::weapon_view::CLIP && !mesh.clips().iter().any(|c| c.name == clip) {
        return crate::weapon_view::pose(name, time);
    }
    if clip == ANIMATOR_CLIP || !mesh.clips().iter().any(|c| c.name == clip) {
        return shared_pose(name, store.revision(name)?, mesh, clip, time);
    }
    if !mesh.model.has_bone_correctives() && !mesh.model.bones.is_empty() {
        let palette = mesh.sample_clip_palette(clip, f64::from(time), true)?;
        let limit_lines = limit_lines(name, mesh, clip, time, &palette.bones.iter().map(|(n, b)| (n.clone(), b.position)).collect());
        let bone_dual_quats = palette
            .dual_quats
            .into_iter()
            .map(|[r, d]| [r.map(narrow_one), d.map(narrow_one)])
            .collect();
        let bones = mesh
            .model
            .bones
            .iter()
            .map(|bone| {
                let at = palette.bones.get(&bone.name);
                let parent = bone.parent.as_ref().and_then(|p| mesh.model.bones.iter().position(|other| &other.name == p)).map(index);
                SnapshotBone {
                    name: bone.name.clone(),
                    head: narrow(at.map_or(bone.position, |b| b.position)),
                    tail: at.map_or(bone.tail, |b| b.tail).map(narrow),
                    parent,
                }
            })
            .collect();
        let mut out = SnapshotPose { positions: Vec::new(), bones, bone_dual_quats, limit_lines };
        crate::held_weapon::extend_pose(name, &mut out, false);
        return Ok(out);
    }
    let posed = mesh.sample_clip_worn(clip, f64::from(time), true, &crate::held::wearing(name))?;
    let positions = mesh.model.vertices.iter().map(|(id, rest)| narrow(posed.vertices.get(id).copied().unwrap_or(*rest))).collect();
    let bones = mesh
        .model
        .bones
        .iter()
        .map(|bone| {
            let at = posed.bones.get(&bone.name);
            let parent = bone.parent.as_ref().and_then(|p| mesh.model.bones.iter().position(|other| &other.name == p)).map(index);
            SnapshotBone {
                name: bone.name.clone(),
                head: narrow(at.map_or(bone.position, |b| b.position)),
                tail: at.map_or(bone.tail, |b| b.tail).map(narrow),
                parent,
            }
        })
        .collect();
    let limit_lines = limit_lines(name, mesh, clip, time, &posed.bones.iter().map(|(n, b)| (n.clone(), b.position)).collect());
    Ok(SnapshotPose { positions, bones, bone_dual_quats: Vec::new(), limit_lines })
}

/// The joint-limit lines of a document's own clip `clip` at `time`, with the posed `heads`.
fn limit_lines(name: &str, mesh: &genos_meshkernel::Mesh, clip: &str, time: f32, heads: &BTreeMap<String, [f64; 3]>) -> Vec<genos_scene::SnapshotLimitLine> {
    if !crate::limit_view::wanted(name) {
        return Vec::new();
    }
    let turns = mesh.clip_turns(clip, f64::from(time), true).unwrap_or_default();
    crate::limit_view::lines_for(name, mesh, &genos_meshkernel::limit_draw::mesh_joints(mesh, &turns, heads))
}

/// Start every viewer animator over: a skeleton's limits changed, and the
/// clamp reads them when the animator is built.
pub(crate) fn restart_animators() {
    for shared in lock(&SHARED).values_mut() {
        shared.animator = None;
    }
}

/// Where saved mesh documents are looked for, under the repository root.
const DOCUMENT_ROOTS: [&str; 2] = ["assets", "genos-debug"];

/// Saved mesh documents under the repository's `assets/` and `genos-debug/`,
/// as paths from the repository root: every `.json` file (not a
/// `.history.json`) that starts as a genos mesh document. At most 200, four
/// folders deep.
#[must_use]
pub fn view_files() -> Vec<String> {
    let root = genos_scene_lib::repo_root();
    let mut found = Vec::new();
    for top in DOCUMENT_ROOTS {
        walk(&root.join(top), 0, &mut found);
    }
    found.sort();
    found.truncate(200);
    found.into_iter().filter_map(|path| path.strip_prefix(&root).ok().map(|p| p.to_string_lossy().into_owned())).collect()
}

fn walk(dir: &std::path::Path, depth: usize, found: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "target" || name == "sessions" {
            continue;
        }
        if path.is_dir() {
            if depth < 4 {
                walk(&path, depth + 1, found);
            }
        } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) && !name.to_ascii_lowercase().ends_with(".history.json") && is_document(&path) {
            found.push(path);
        }
    }
}

/// Whether the file starts as a saved genos mesh document.
fn is_document(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0_u8; 256];
    let read = std::fs::File::open(path).and_then(|mut file| file.read(&mut head)).unwrap_or(0);
    String::from_utf8_lossy(&head[..read]).contains("genos-mesh-document")
}

/// Open the saved document at `path` (project first, then the engine, or absolute)
/// as a native document named after the file, and reply with that name. A
/// document already open by that name is left as it is.
///
/// # Errors
/// The file does not load as a mesh document.
pub fn view_open_file(path: &str) -> Result<String, String> {
    use genos_mcp::json::{object, string};
    let local = std::path::absolute(path).map_err(|e| format!("{path}: {e}"))?;
    let full = if local.exists() { local } else { genos_scene_lib::repo_root().join(path) };
    let name = full.file_stem().map(|stem| stem.to_string_lossy().into_owned()).filter(|stem| !stem.is_empty()).ok_or_else(|| format!("{path} names no file"))?;
    if view_revision(&name).is_some() {
        return Ok(name);
    }
    let run = |tool: &str, args: genos_mcp::json::Value| crate::mesh_documents::run(None, tool, &args).unwrap_or_else(|| Err(format!("{tool} is not a document tool")));
    if full.is_dir() && full.join("project.json").is_file() {
        run(
            "mesh_doc_open",
            object([
                ("name", string(name.clone())),
                ("native", object([("import", string(full.to_string_lossy().into_owned()))])),
            ]),
        )?;
        return Ok(name);
    }
    run("mesh_doc_open", object([("name", string(name.clone())), ("native", object([]))]))?;
    let loaded = run(
        "mesh_doc_command",
        object([
            ("name", string(name.clone())),
            ("command", object([("command", string("load")), ("path", string(full.to_string_lossy().into_owned()))])),
        ]),
    );
    if let Err(err) = loaded {
        let _ = run("mesh_doc_close", object([("name", string(name))]));
        return Err(err);
    }
    lock(&OPENED_FILES).insert(name.clone(), full);
    Ok(name)
}

/// Take the open native document `name` back to its checkpoint `checkpoint`,
/// as `checkpoint_revert` does: one undoable step in its journal.
///
/// # Errors
/// `name` is not open, or it has no kept checkpoint `checkpoint`.
pub fn view_checkpoint(name: &str, checkpoint: &str) -> Result<(), String> {
    use genos_mcp::json::{object, string};
    let command = object([("command", string("checkpoint_revert")), ("name", string(checkpoint))]);
    crate::mesh_documents::run(None, "mesh_doc_command", &object([("name", string(name)), ("command", command)]))
        .unwrap_or_else(|| Err("mesh_doc_command is not a document tool".into()))
        .map(|_| ())
}

/// Every check on every model: one line each, failed when any model fails it.
fn checks(models: &[(Model, Vec<[u64; 2]>)]) -> Vec<SnapshotCheck> {
    const NAMES: [&str; 5] = ["topology", "uv", "skin", "pose", "budget"];
    let mut lines: Vec<SnapshotCheck> = NAMES.iter().map(|name| SnapshotCheck { name: (*name).to_owned(), ok: true, detail: String::new() }).collect();
    for (model, _) in models {
        let report = genos_meshcheck::run(model, &genos_meshcheck::Options::default());
        let summary = report.summary();
        for line in &mut lines {
            let prefix = format!("{}:", line.name);
            let failure = report.failures.iter().find(|text| text.starts_with(&prefix));
            if let Some(failure) = failure.filter(|_| line.ok) {
                line.ok = false;
                line.detail = failure.trim_start_matches(&prefix).trim().to_owned();
            } else if line.ok && line.detail.is_empty() {
                line.detail = summary.lines().find(|text| text.starts_with(&prefix)).map(|text| text.trim_start_matches(&prefix).trim().to_owned()).unwrap_or_default();
            }
        }
    }
    lines
}

#[cfg(test)]
#[path = "mesh_snapshot_gates.rs"]
mod gates;

#[cfg(test)]
#[path = "mesh_snapshot_slot_hides.rs"]
mod slot_hides;

#[cfg(test)]
#[path = "held_weapon_gates.rs"]
mod held_weapon_gates;

#[cfg(test)]
#[path = "held_carry_gates.rs"]
mod held_carry_gates;

#[cfg(test)]
#[path = "aim_stance_gates.rs"]
mod aim_stance_gates;

#[cfg(test)]
#[path = "body_rom_gates.rs"]
mod body_rom;

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
    use super::*;
    use genos_mcp::json::{self, Value};

    fn ask(tool: &str, args: &str) -> Result<Value, String> {
        crate::mesh_documents::run(None, tool, &json::parse(args).expect("json")).expect("ours")
    }

    #[test]
    fn a_native_cube_reads_as_faces_and_follows_an_edit_by_revision() {
        let name = "snapshot-cube";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        assert!(view_names().iter().any(|n| n == name));
        let first = view_snapshot(name).expect("snapshot");
        assert_eq!(first.kind, "native");
        assert_eq!(first.positions.len(), 8);
        assert_eq!(first.faces.len(), 6);
        assert_eq!(first.edges().len(), 12);
        assert_eq!(first.checks.len(), 5);
        assert_eq!(view_revision(name), Some(first.revision));
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":[{{"command":"select","by":"ids","mode":"face","faces":[6]}},{{"command":"select_extrude","distance":1}}]}}"#)).expect("edit");
        assert_ne!(view_revision(name), Some(first.revision));
        let next = view_snapshot(name).expect("snapshot");
        assert!(next.faces.len() > first.faces.len());
        assert!(view_snapshot("never-opened").is_err());
        assert_eq!(view_revision("never-opened"), None);
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    #[test]
    fn the_mannequin_fires_while_it_walks_and_its_legs_keep_the_walk() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return; // A clone without the LFS bytes has no mannequin.
        }
        let name = "snapshot-mannequin-anim";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let snapshot = view_snapshot(name).expect("snapshot");
        assert_eq!(snapshot.clips.first().map(|c| c.name.as_str()), Some(ANIMATOR_CLIP), "a document with an animator lists it first");
        let walk = BTreeMap::from([("speed".to_owned(), 1.4), ("firing".to_owned(), 0.0)]);
        anim_params(name, &walk).expect("walk");
        let walking = view_pose(name, ANIMATOR_CLIP, 2.0).expect("walking");
        anim_params(name, &BTreeMap::from([("firing".to_owned(), 1.0)])).expect("fire");
        let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
        let firing = view_pose(name, ANIMATOR_CLIP, 2.0).expect("firing");
        let state = anim_params(name, &BTreeMap::new()).expect("state");
        let layers = state.get("layers").and_then(Value::as_array).expect("layers");
        assert!(layers.iter().any(|l| l.get("name").and_then(Value::as_str) == Some("fire") && l.get("weight").and_then(Value::as_f64) == Some(1.0)), "{state:?}");
        let head = |pose: &SnapshotPose, bone: &str| pose.bones.iter().find(|b| b.name == bone).map(|b| b.head).expect(bone);
        for leg in ["thigh_l", "shin_l", "foot_r"] {
            assert_eq!(head(&walking, leg), head(&firing, leg), "{leg} is outside the upper-body mask and keeps the walk");
        }
        assert_ne!(head(&walking, "hand_r"), head(&firing, "hand_r"), "the right hand plays the fire layer");
        assert!(anim_params(name, &BTreeMap::from([("jump".to_owned(), 1.0)])).is_err_and(|e| e.contains("no parameter jump")));
    }

    #[test]
    fn the_rifle_points_where_the_mannequin_aims_across_the_aim_grid() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-aim";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let rifle = |pitch: f32, yaw: f32| {
            anim_params(name, &BTreeMap::from([("aim_pitch".to_owned(), pitch), ("aim_yaw".to_owned(), yaw), ("aiming".to_owned(), 1.0)])).expect("aim");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            let pose = view_pose(name, ANIMATOR_CLIP, 1.0).expect("aimed");
            let weapon = pose.bones.iter().find(|b| b.name == "weapon").expect("weapon bone");
            let tail = weapon.tail.expect("the weapon bone has a tail");
            let d = [tail[0] - weapon.head[0], tail[1] - weapon.head[1], tail[2] - weapon.head[2]];
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            [d[0] / n, d[1] / n, d[2] / n]
        };
        let level = rifle(0.0, 0.0);
        // Pitch up turns about -X, yaw left about +Y (the mannequin faces +Z, +Y up).
        let turn = |v: [f32; 3], pitch: f32, yaw: f32| {
            let (sp, cp) = (-pitch).to_radians().sin_cos();
            let p = [v[0], cp * v[1] - sp * v[2], sp * v[1] + cp * v[2]];
            let (sy, cy) = yaw.to_radians().sin_cos();
            [cy * p[0] + sy * p[2], p[1], -sy * p[0] + cy * p[2]]
        };
        for (pitch, yaw) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -40.0), (20.0, -20.0), (45.0, 45.0)] {
            let want = turn(level, pitch, yaw);
            let got = rifle(pitch, yaw);
            let cos = (want[0] * got[0] + want[1] * got[1] + want[2] * got[2]).clamp(-1.0, 1.0);
            let off = cos.acos().to_degrees();
            assert!(off < 5.0, "aim pitch {pitch} yaw {yaw}: the rifle is {off} degrees off the aim");
        }
    }

    #[test]
    fn walking_and_running_left_side_step_with_the_hips_forward_and_the_feet_apart() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-strafe";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let cycle = |speed: f32, angle: f32| {
            anim_params(name, &BTreeMap::from([("speed".to_owned(), speed), ("move_angle".to_owned(), angle), ("aiming".to_owned(), 0.0), ("feet".to_owned(), 0.0)])).expect("params");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            (1..=24)
                .map(|k| {
                    let pose = view_pose(name, ANIMATOR_CLIP, f32::from(u8::try_from(k).unwrap_or(0)) / 24.0).expect("pose");
                    let at = |b: &str| pose.bones.iter().find(|x| x.name == b).map(|x| x.head).expect(b);
                    (at("foot_l"), at("foot_r"), at("thigh_l"), at("thigh_r"))
                })
                .collect::<Vec<_>>()
        };
        let facing = |l: [f32; 3], r: [f32; 3]| (r[2] - l[2]).atan2(r[0] - l[0]).to_degrees();
        let forward = cycle(1.4, 0.0);
        let hips_forward = facing(forward[0].2, forward[0].3);
        for (speed, label) in [(1.4, "walk"), (3.8, "run")] {
            let left = cycle(speed, 90.0);
            let gaps: Vec<f32> = left.iter().map(|(l, r, _, _)| l[0] - r[0]).collect();
            let narrowest = gaps.iter().copied().fold(f32::INFINITY, f32::min);
            let widest = gaps.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            assert!(narrowest > 0.05, "{label} left: the feet never cross (narrowest {narrowest} m)");
            assert!(widest > narrowest + 0.12, "{label} left: the left foot steps out and the right closes in ({narrowest} to {widest} m)");
            for (_, _, tl, tr) in &left {
                let turn = (facing(*tl, *tr) - hips_forward + 540.0).rem_euclid(360.0) - 180.0;
                assert!(turn.abs() < 20.0, "{label} left: the hips stay forward ({turn} degrees)");
            }
            let lift_l = left.iter().map(|(l, _, _, _)| l[1]).fold(f32::NEG_INFINITY, f32::max) - left.iter().map(|(l, _, _, _)| l[1]).fold(f32::INFINITY, f32::min);
            assert!(lift_l > 0.02, "{label} left: the left foot lifts to step ({lift_l} m)");
        }
    }

    #[test]
    fn a_turn_and_a_half_of_the_movement_angle_through_the_seam_jerks_no_foot_more_than_a_straight_cycle() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-turn";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        // The largest second difference of a bone head over ticks (m per tick per tick):
        // a jump in the blend shows as a spike well over what the cycle itself has.
        let jerk = |speed: f32, turning: bool| {
            anim_params(name, &BTreeMap::from([("speed".to_owned(), speed), ("move_angle".to_owned(), 0.0), ("aiming".to_owned(), 0.0), ("feet".to_owned(), 0.0)])).expect("params");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            let mut heads: Vec<Vec<[f32; 3]>> = Vec::new();
            for tick in 1..=720_u16 {
                if turning {
                    // A turn and a half over 12 s, through the -180/180 seam.
                    let angle = (f32::from(tick) * 0.75 + 180.0).rem_euclid(360.0) - 180.0;
                    anim_params(name, &BTreeMap::from([("move_angle".to_owned(), angle)])).expect("angle");
                }
                let pose = view_pose(name, ANIMATOR_CLIP, f32::from(tick) / 60.0).expect("pose");
                let at = |b: &str| pose.bones.iter().find(|x| x.name == b).map(|x| x.head).expect(b);
                heads.push(["foot_l", "foot_r", "pelvis", "hand_l", "hand_r"].map(at).to_vec());
            }
            let mut worst = 0.0_f32;
            for w in heads.windows(3) {
                for b in 0..w[0].len() {
                    let d = (0..3).map(|k| (w[2][b][k] - 2.0 * w[1][b][k] + w[0][b][k]).powi(2)).sum::<f32>().sqrt();
                    worst = worst.max(d);
                }
            }
            worst
        };
        for speed in [1.4_f32, 3.8] {
            let straight = jerk(speed, false);
            let turning = jerk(speed, true);
            assert!(turning <= 1.5 * straight + 0.01, "at {speed} m/s a full turn of move_angle jerks a bone head {turning} m/tick² against {straight} going straight");
        }
    }

    #[test]
    fn the_grip_curls_only_the_fingers_toward_the_palm() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-grip";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let pose = |grip: f32| {
            anim_params(name, &BTreeMap::from([("grip".to_owned(), grip), ("hold".to_owned(), 0.0), ("speed".to_owned(), 0.0)])).expect("params");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            view_pose(name, ANIMATOR_CLIP, 1.0).expect("pose")
        };
        let (open_hand, gripped) = (pose(0.0), pose(1.0));
        let finger = |b: &SnapshotBone| ["thumb_", "index_", "middle_", "ring_", "pinky_"].iter().any(|f| b.name.starts_with(f));
        for (a, b) in open_hand.bones.iter().zip(&gripped.bones) {
            if !finger(a) {
                assert_eq!(a.head, b.head, "{} is not a finger and does not move with the grip", a.name);
            }
        }
        let gap = |pose: &SnapshotPose, tip: &str, palm: &str| {
            let at = |n: &str| pose.bones.iter().find(|b| b.name == n).expect(n);
            let t = at(tip).tail.expect("tail");
            let p = at(palm).head;
            ((t[0] - p[0]).powi(2) + (t[1] - p[1]).powi(2) + (t[2] - p[2]).powi(2)).sqrt()
        };
        for (tip, palm) in [("middle_3_r", "hand_r"), ("ring_3_r", "hand_r"), ("middle_3_l", "hand_l")] {
            let (before, after) = (gap(&open_hand, tip, palm), gap(&gripped, tip, palm));
            assert!(after < before - 0.01, "{tip}: the grip brings the fingertip in toward the wrist: {before} -> {after}");
        }
    }

    #[test]
    fn the_left_hand_holds_the_foregrip_while_the_mannequin_aims_and_fires() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-ik";
        // The foregrip is the held rifle's own socket.
        crate::held::tests::mannequin(name).expect("the mannequin");
        let wrist = |grip: f32, pitch: f32, yaw: f32, firing: f32| {
            // Not aiming leaves the arms to the walk, which swings them off the rifle.
            let aiming = if firing > 0.0 || pitch != 0.0 { 1.0 } else { 0.0 };
            let params = BTreeMap::from([("hold".to_owned(), grip), ("aim_pitch".to_owned(), pitch), ("aim_yaw".to_owned(), yaw), ("firing".to_owned(), firing), ("speed".to_owned(), 1.4), ("aiming".to_owned(), aiming)]);
            anim_params(name, &params).expect("params");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            let pose = view_pose(name, ANIMATOR_CLIP, 1.1).expect("pose");
            let state = anim_params(name, &BTreeMap::new()).expect("state");
            let miss = state.get("ik").and_then(Value::as_array).and_then(|l| l.first()).and_then(|i| i.get("miss_m")).and_then(Value::as_f64);
            (pose.bones.iter().find(|b| b.name == "hand_l").map(|b| b.head).expect("hand_l"), miss)
        };
        for (pitch, yaw, firing) in [(0.0, 0.0, 0.0), (30.0, 20.0, 0.0), (-20.0, -30.0, 1.0)] {
            let (_, miss) = wrist(1.0, pitch, yaw, firing);
            let miss = miss.expect("the IK ran");
            assert!(miss < 1e-3, "aim {pitch} {yaw}, firing {firing}: the left wrist is {miss} m off the foregrip");
        }
        let (free, _) = wrist(0.0, 0.0, 0.0, 0.0);
        let (held, miss) = wrist(1.0, 0.0, 0.0, 0.0);
        let moved = ((free[0] - held[0]).powi(2) + (free[1] - held[1]).powi(2) + (free[2] - held[2]).powi(2)).sqrt();
        assert!(moved > 0.01 && miss.is_some_and(|m| m < 1e-3), "walking without aiming swings the left hand off the rifle, and the IK puts it back: moved {moved} m, miss {miss:?}");
    }

    #[test]
    fn the_feet_stand_on_a_step_and_a_slope_and_the_pelvis_drops_for_the_lower_foot() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-feet";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let stand = |kind: &str, a: f32| {
            anim_ground(name, kind, a, 0.0).expect("ground");
            anim_params(name, &BTreeMap::from([("speed".to_owned(), 0.0)])).expect("params");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            let pose = view_pose(name, ANIMATOR_CLIP, 0.5).expect("pose");
            let state = anim_params(name, &BTreeMap::new()).expect("state");
            let feet = state.get("feet").cloned().expect("feet");
            let at = |b: &str| pose.bones.iter().find(|x| x.name == b).map(|x| x.head).expect(b);
            (at("foot_l"), at("foot_r"), at("pelvis"), feet)
        };
        let (flat_l, flat_r, flat_pelvis, _) = stand("flat", 0.0);
        let (step_l, step_r, step_pelvis, feet) = stand("step", 0.15);
        assert!(flat_l[0] > 0.0 && flat_r[0] < 0.0, "the left foot is on +x, under the step");
        assert!((step_l[1] - flat_l[1] - 0.15).abs() < 0.01, "the left ankle rises onto the 15 cm step: {} -> {}", flat_l[1], step_l[1]);
        assert!((step_r[1] - flat_r[1]).abs() < 0.01, "the right ankle stays on the floor");
        assert!((step_pelvis[1] - flat_pelvis[1]).abs() < 0.01, "the pelvis stays: the lower foot did not drop");
        let misses = feet.get("miss_m").and_then(Value::as_array).expect("misses");
        assert!(misses.iter().all(|m| m.as_f64().is_some_and(|m| m < 0.01)), "{feet:?}");
        let (slope_l, slope_r, slope_pelvis, _) = stand("slope", 20.0);
        let rise = 20.0_f32.to_radians().tan();
        for (got, flat) in [(slope_l, flat_l), (slope_r, flat_r)] {
            assert!((got[1] - flat[1] - flat[2] * rise).abs() < 0.015, "on a 20 degree slope an ankle at z {} sits {} up, not {}", flat[2], flat[2] * rise, got[1] - flat[1]);
        }
        let lower = (flat_l[2] * rise).min(flat_r[2] * rise);
        assert!((slope_pelvis[1] - flat_pelvis[1] - lower).abs() < 0.01, "the pelvis drops by the lower foot's drop: {lower}");
        // Standing on the slope, each foot turns to it: the heel-to-toe line rises with the slope.
        let pitch = |ground: &str, a: f32| {
            anim_ground(name, ground, a, 0.0).expect("ground");
            let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
            let pose = view_pose(name, ANIMATOR_CLIP, 0.5).expect("pose");
            let at = |b: &str| pose.bones.iter().find(|x| x.name == b).map(|x| x.head).expect(b);
            let (ankle, toes) = (at("foot_l"), at("toes_l"));
            (toes[1] - ankle[1]).atan2(toes[2] - ankle[2]).to_degrees()
        };
        let (flat_pitch, slope_pitch) = (pitch("flat", 0.0), pitch("slope", 20.0));
        assert!((slope_pitch - flat_pitch - 20.0).abs() < 3.0, "the left foot pitches up with the 20 degree slope: {flat_pitch} -> {slope_pitch}");
    }

    #[test]
    fn walking_sets_down_and_lifts_the_left_foot_by_its_plant_curve_and_the_head_looks_at_the_aim() {
        let file = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let name = "snapshot-mannequin-plant";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        anim_ground(name, "step", 0.15, 0.0).expect("ground");
        anim_params(name, &BTreeMap::from([("speed".to_owned(), 1.4), ("aiming".to_owned(), 0.0), ("aim_yaw".to_owned(), 40.0), ("aim_pitch".to_owned(), 0.0)])).expect("params");
        let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
        let head = view_snapshot(name).expect("snapshot").bones.iter().position(|b| b.name == "head").expect("head");
        let mut plants = Vec::new();
        for k in 1..=30u8 {
            let pose = view_pose(name, ANIMATOR_CLIP, f32::from(k) / 30.0).expect("pose");
            let state = anim_params(name, &BTreeMap::new()).expect("state");
            let plant = state.get("feet").and_then(|f| f.get("plant")).and_then(Value::as_array).and_then(|p| p.first()).and_then(Value::as_f64).expect("plant");
            plants.push(plant);
            // The head's forward (+z at rest) turned by its skinning rotation.
            let r = pose.bone_dual_quats[head][0];
            let forward = genos_scene::Quat::new(r[0], r[1], r[2], r[3]).rotate(genos_scene::Vec3::new(0.0, 0.0, 1.0));
            let yaw = forward.x.atan2(forward.z).to_degrees();
            assert!((yaw - 40.0).abs() < 3.0, "walking forward without aiming, the head looks 40 degrees left at the aim: {yaw}");
        }
        let (low, high) = plants.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        assert!(low < 0.05 && high > 0.95, "over a walk cycle the left foot is set down and lifted: plant {low} to {high}");
    }

    #[test]
    fn a_clip_from_a_clip_set_is_listed_and_plays_like_the_same_clip_held_by_the_document() {
        let name = "snapshot-shared";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        let run = |command: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{command}}}"#)).expect(command);
        run(r#"{"command":"add_bone","name":"root","position":[0,-0.5,0],"tail":[0,0.5,0]}"#);
        run(r#"{"command":"auto_weights"}"#);
        let set = "target/test-clips/turns.clips";
        let file = genos_scene_lib::repo_root().join(set);
        std::fs::create_dir_all(file.parent().expect("dir")).expect("dir");
        let track = r#"[{"bone":"root","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]"#;
        std::fs::write(&file, format!(r#"{{"format":"genos-clip-set","version":1,"skeleton":{{"path":"x.skeleton"}},"clips":[{{"name":"spin","duration":1,"tracks":{track}}}]}}"#)).expect("clip set");
        run(&format!(r#"{{"command":"set_clip_sets","clip_sets":[{{"path":"{set}"}}]}}"#));
        let snapshot = view_snapshot(name).expect("snapshot");
        assert!(snapshot.clips.iter().any(|c| c.name == "spin"), "the clip set's clip is listed: {:?}", snapshot.clips);
        let shared = view_pose(name, "spin", 0.25).expect("shared");
        run(&format!(r#"{{"command":"set_clip","name":"own_spin","duration":1,"tracks":{track}}}"#));
        let own = view_pose(name, "own_spin", 0.25).expect("own");
        assert_eq!(shared.bone_dual_quats.len(), own.bone_dual_quats.len());
        for (a, b) in shared.bone_dual_quats.iter().zip(&own.bone_dual_quats) {
            let sign = if a[0].iter().zip(&b[0]).map(|(x, y)| x * y).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
            for part in 0..2 {
                for c in 0..4 {
                    assert!((sign * a[part][c] - b[part][c]).abs() < 1e-4, "the bridge plays the clip set's clip as the kernel plays its own: {a:?} vs {b:?}");
                }
            }
        }
        assert!(view_pose(name, "nowhere", 0.0).is_err_and(|e| e.contains("or its clip sets")));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_native_document_brings_its_colours_slots_and_clips_and_poses_and_opens_from_a_file() {
        let name = "snapshot-dressed";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        let _ = ask("mesh_doc_close", r#"{"name":"snapshot-dressed-saved"}"#);
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        let run = |command: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{command}}}"#)).expect(command);
        // The top four corners are the lid, worn in slot "cover"; the lid is red.
        let read = run(r#"{"command":"read"}"#);
        // `read` lists vertices as {"id": [x, y, z]}.
        let Some(Value::Object(vertices)) = read.get("reply").and_then(|r| r.get("vertices")) else { panic!("read lists vertices") };
        let top: Vec<String> = vertices
            .iter()
            .filter(|(_, at)| at.as_array().and_then(|p| p.get(1)).and_then(Value::as_f64).is_some_and(|y| y > 0.0))
            .map(|(id, _)| id.clone())
            .collect();
        run(&format!(r#"{{"command":"add_part","name":"lid","vertices":[{}]}}"#, top.join(",")));
        run(r#"{"command":"set_part_color","name":"lid","color":[0.8,0.1,0.1]}"#);
        run(r#"{"command":"set_slot","name":"cover","order":1,"alternatives":["lid"],"active":"lid"}"#);
        run(r#"{"command":"add_bone","name":"root","position":[0,-0.5,0],"tail":[0,0.5,0]}"#);
        run(r#"{"command":"auto_weights"}"#);
        run(r#"{"command":"set_clip","name":"turn","duration":1,"tracks":[{"bone":"root","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]}"#);
        let snapshot = view_snapshot(name).expect("snapshot");
        assert_eq!(snapshot.face_colors.len(), snapshot.faces.len());
        assert_eq!(snapshot.face_colors.iter().filter(|c| c.is_some()).count(), 1, "only the top face is all lid");
        assert_eq!(snapshot.slots.len(), 1);
        assert_eq!(snapshot.part_faces.get("lid").map(Vec::len), Some(1));
        assert_eq!(snapshot.clips.first().map(|c| c.name.as_str()), Some("turn"));
        assert!(snapshot.texture.is_none() && snapshot.face_uvs.is_empty(), "no texture set");
        let rest = view_pose(name, "turn", 0.0).expect("rest");
        let turned = view_pose(name, "turn", 0.5).expect("turned");
        assert_eq!(turned.bone_dual_quats.len(), snapshot.bones.len());
        assert_ne!(rest.bone_dual_quats, turned.bone_dual_quats, "half way through the clip the bone palette has turned");
        let mut rest_pos = Vec::new();
        let mut turned_pos = Vec::new();
        MeshSnapshot::skin_positions_cpu(&snapshot.positions, &snapshot.skin_influences, &rest.bone_dual_quats, &mut rest_pos);
        MeshSnapshot::skin_positions_cpu(&snapshot.positions, &snapshot.skin_influences, &turned.bone_dual_quats, &mut turned_pos);
        assert_eq!(turned_pos.len(), snapshot.positions.len());
        assert_ne!(rest_pos, turned_pos, "half way through the clip the box has turned");
        assert!(view_pose(name, "jump", 0.0).is_err());
        let dir = std::env::temp_dir().join("genos-snapshot-open");
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(format!("{name}.json"));
        run(&format!(r#"{{"command":"save","path":"{}"}}"#, path.display()));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        let opened = view_open_file(&path.to_string_lossy()).expect("opens");
        assert_eq!(opened, name);
        assert_eq!(view_snapshot(&opened).expect("snapshot").clips.len(), 1, "the clip came back with the file");
        assert!(view_open_file(&dir.join("missing.json").to_string_lossy()).is_err());
        assert!(view_names().iter().all(|n| n != "missing"), "a file that does not load leaves nothing open");
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_viewers_cpu_pose_adds_the_bone_correctives_as_the_kernel_does() {
        let name = "snapshot-correctives";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        let run = |command: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{command}}}"#)).expect(command);
        run(r#"{"command":"add_bone","name":"root","position":[0,-0.5,0],"tail":[0,0,0]}"#);
        run(r#"{"command":"add_bone","name":"top","parent":"root","position":[0,0,0],"tail":[0,0.5,0]}"#);
        run(r#"{"command":"auto_weights"}"#);
        // The parent turns too, so the offset must turn with it and the weight must read the child's own turn. The clip loops: sample before its end.
        run(r#"{"command":"set_clip","name":"bend","duration":1,"tracks":[{"bone":"root","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,40,0]}]},{"bone":"top","keys":[{"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,80]}]}]}"#);
        let snapshot = view_snapshot(name).expect("snapshot");
        let top = snapshot.positions.iter().position(|p| p[1] > 0.0).expect("a top corner");
        let id = {
            let native = lock(&NATIVE);
            let mesh = native.as_ref().and_then(|store| store.value(name).ok()).expect("open");
            *mesh.model.vertices.keys().nth(top).expect("id")
        };
        run(&format!(r#"{{"command":"add_corrective_shape","name":"fix","bone":"top","axis":"z","trigger_deg":90,"falloff_deg":90,"deltas":{{"{id}":[0.1,0.2,0.05]}}}}"#));
        let snapshot = view_snapshot(name).expect("snapshot");
        assert_eq!(snapshot.bone_correctives.len(), 1);
        for time in [0.0_f32, 0.5, 0.95] {
            let kernel = view_pose(name, "bend", time).expect("kernel pose");
            let dqs: Vec<[[f32; 4]; 2]> = {
                let native = lock(&NATIVE);
                let mesh = native.as_ref().and_then(|store| store.value(name).ok()).expect("open");
                let palette = mesh.sample_clip_palette("bend", f64::from(time), true).expect("palette");
                palette.dual_quats.into_iter().map(|[r, d]| [r.map(narrow_one), d.map(narrow_one)]).collect()
            };
            let mut skinned = Vec::new();
            MeshSnapshot::skin_positions_cpu(&snapshot.positions, &snapshot.skin_influences, &dqs, &mut skinned);
            let plain = skinned.clone();
            MeshSnapshot::apply_bone_correctives(&snapshot.bone_correctives, &dqs, &mut skinned);
            for (at, (viewer, kernel)) in skinned.iter().zip(&kernel.positions).enumerate() {
                for k in 0..3 {
                    assert!((viewer[k] - kernel[k]).abs() < 1e-4, "t {time} vertex {at}: viewer {viewer:?} kernel {kernel:?}");
                }
            }
            let moved = (0..3).map(|k| (skinned[top][k] - plain[top][k]).powi(2)).sum::<f32>().sqrt();
            if time > 0.9 {
                assert!(moved > 0.1, "the corrective moves the corner at full bend ({moved})");
            } else if time < 0.1 {
                assert!(moved < 1e-6, "no corrective at rest ({moved})");
            }
        }
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    #[test]
    fn a_native_snapshot_carries_each_options_hides_and_shapes_and_the_slot_shape_offsets() {
        let name = "snapshot-hides";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        let run = |command: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{command}}}"#)).expect(command);
        let read = run(r#"{"command":"read"}"#);
        let Some(Value::Object(vertices)) = read.get("reply").and_then(|r| r.get("vertices")) else { panic!("read lists vertices") };
        let top: Vec<String> = vertices
            .iter()
            .filter(|(_, at)| at.as_array().and_then(|p| p.get(1)).and_then(Value::as_f64).is_some_and(|y| y > 0.0))
            .map(|(id, _)| id.clone())
            .collect();
        run(&format!(r#"{{"command":"add_part","name":"top","vertices":[{}]}}"#, top.join(",")));
        run(&format!(r#"{{"command":"add_corrective_shape","name":"lift","driver":"slots","deltas":{{"{}":[0,0.25,0]}}}}"#, top[0]));
        run(r#"{"command":"set_slot","name":"hat","order":2,"optional":true,"default":"cap","options":[{"name":"cap","parts":[],"hides":["top"],"shapes":{"lift":1}}]}"#);
        let snapshot = view_snapshot(name).expect("snapshot");
        assert!(!snapshot.has_correctives, "a slot shape needs no CPU pose");
        let slot = snapshot.slots.first().expect("a slot");
        assert_eq!(slot.hides_of("cap"), ["top".to_owned()]);
        assert_eq!(slot.shapes_of("cap"), [("lift".to_owned(), 1.0)]);
        assert_eq!(snapshot.part_faces.get("top").map(Vec::len), Some(1), "the hidden region's faces");
        let offsets = snapshot.slot_shapes.get("lift").expect("the shape's offsets");
        assert_eq!(offsets.len(), 1);
        let worn = snapshot.worn_positions(&BTreeMap::from([("lift".to_owned(), 1.0)]));
        let at = usize::try_from(offsets[0].0).expect("index");
        assert!((worn[at][1] - snapshot.positions[at][1] - 0.25).abs() < 1e-6);
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    #[test]
    fn each_part_texture_is_its_own_map_set_on_a_slotted_document() {
        let dir = std::env::temp_dir().join(format!("genos-snapshot-part-maps-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let write_png = |file: &str, rgba: [u8; 4]| {
            let bgra = [rgba[2], rgba[1], rgba[0], rgba[3]].repeat(4);
            let path = dir.join(file);
            std::fs::write(&path, genos_debug::png::encode_png(2, 2, &bgra)).expect("png");
            path
        };
        let cloth = write_png("cloth_albedo.png", [200, 10, 10, 255]);
        write_png("cloth_normal.png", [128, 200, 255, 255]);
        write_png("cloth_orm.png", [255, 220, 0, 255]);
        let kit = write_png("kit_albedo.png", [10, 10, 200, 255]);
        write_png("kit_normal.png", [60, 128, 255, 255]);
        let name = "snapshot-part-maps";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        let run = |command: &str| ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{command}}}"#)).expect(command);
        let read = run(r#"{"command":"read"}"#);
        let Some(Value::Object(vertices)) = read.get("reply").and_then(|r| r.get("vertices")) else { panic!("read lists vertices") };
        let all: Vec<String> = vertices.iter().map(|(id, _)| id.clone()).collect();
        let top: Vec<String> = vertices
            .iter()
            .filter(|(_, at)| at.as_array().and_then(|p| p.get(1)).and_then(Value::as_f64).is_some_and(|y| y > 0.0))
            .map(|(id, _)| id.clone())
            .collect();
        run(r#"{"command":"project_uvs","projection":"box","size":1}"#);
        run(&format!(r#"{{"command":"add_part","name":"coat","vertices":[{}]}}"#, all.join(",")));
        run(&format!(r#"{{"command":"add_part","name":"lid","parent":"coat","vertices":[{}]}}"#, top.join(",")));
        run(r#"{"command":"set_slot","name":"top","order":1,"optional":true,"default":"coat","options":[{"name":"coat","parts":["coat"]}]}"#);
        run(&format!(r#"{{"command":"set_texture","part":"coat","path":"{}"}}"#, cloth.display()));
        let reply = run(&format!(r#"{{"command":"set_texture","part":"lid","path":"{}"}}"#, kit.display()));
        assert_eq!(reply.get("reply").and_then(|r| r.get("faces")).and_then(Value::as_u64), Some(1), "the lid owns the top face: {reply:?}");

        let snapshot = view_snapshot(name).expect("snapshot");
        assert!(snapshot.texture.is_none(), "no document texture");
        assert_eq!(snapshot.held_maps.len(), 2, "one map set per part texture");
        assert_eq!(snapshot.face_maps.len(), snapshot.faces.len());
        assert_eq!(snapshot.face_uvs.len(), snapshot.faces.len());
        let colour = |set: u16| snapshot.maps(set).texture.map(|t| t.rgba[0..3].to_vec());
        let reds = (0..snapshot.faces.len()).filter(|f| colour(snapshot.map_set_of(*f)) == Some(vec![200, 10, 10])).count();
        let blues = (0..snapshot.faces.len()).filter(|f| colour(snapshot.map_set_of(*f)) == Some(vec![10, 10, 200])).count();
        assert_eq!((reds, blues), (5, 1), "the lid's face reads its own set, the coat's five faces the coat's");
        let lid_face = (0..snapshot.faces.len()).find(|f| colour(snapshot.map_set_of(*f)) == Some(vec![10, 10, 200])).expect("lid face");
        let lid_maps = snapshot.maps(snapshot.map_set_of(lid_face));
        assert_eq!(lid_maps.normal_map.map(|t| t.rgba[0]), Some(60), "the normal map beside the part's image");
        let coat_maps = snapshot.maps(snapshot.map_set_of((0..snapshot.faces.len()).find(|f| *f != lid_face).expect("a coat face")));
        assert_eq!(coat_maps.roughness_map.map(|t| t.rgba[0]), Some(220), "roughness from the ORM beside the coat image");
        assert_eq!(snapshot.part_faces.get("coat").map(Vec::len), Some(6), "the slot still sees its option's faces");

        // A child part with no texture of its own takes its parent's: clearing the lid's gives it the coat's.
        run(r#"{"command":"set_texture","part":"lid","path":null}"#);
        let cleared = view_snapshot(name).expect("snapshot");
        assert_eq!(cleared.held_maps.len(), 1);
        assert!(cleared.face_maps.iter().all(|s| *s == 1));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_and_asset_snapshots_load_sibling_and_explicit_pbr_maps() {
        let dir = std::env::temp_dir().join(
            format!("genos-snapshot-pbr-{}-{:?}", std::process::id(), std::thread::current().id())
                .replace(['(', ')'], ""),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let write_png = |file: &str, rgba: [u8; 4]| {
            let bgra = [rgba[2], rgba[1], rgba[0], rgba[3]].repeat(4);
            let path = dir.join(file);
            std::fs::write(&path, genos_debug::png::encode_png(2, 2, &bgra)).expect("png");
            path
        };
        let albedo = write_png("crate_albedo.png", [180, 120, 80, 255]);
        let normal = write_png("crate_normal.png", [128, 180, 255, 255]);
        let ao = write_png("crate_ao.png", [200, 200, 200, 255]);
        let rough = write_png("crate_roughness.png", [96, 96, 96, 255]);
        let metal = write_png("crate_metallic.png", [40, 40, 40, 255]);

        let mesh_name = "snapshot-pbr-mesh";
        let asset_name = "snapshot-pbr-asset";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{mesh_name}"}}"#));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{asset_name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{mesh_name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{mesh_name}","command":{{"command":"project_uvs","projection":"box","size":1}}}}"#)).expect("uv");
        ask("mesh_doc_command", &format!(r#"{{"name":"{mesh_name}","command":{{"command":"set_texture","path":"{}"}}}}"#, albedo.display())).expect("tex");

        let native_snap = view_snapshot(mesh_name).expect("native snapshot");
        assert!(native_snap.texture.is_some());
        assert!(native_snap.normal_map.is_some());
        assert!(native_snap.ao_map.is_some());
        assert!(native_snap.roughness_map.is_some());
        assert!(native_snap.metallic_map.is_some());
        assert_eq!(native_snap.face_uvs.len(), native_snap.faces.len());

        ask("mesh_doc_open", &format!(r#"{{"name":"{asset_name}","asset":true}}"#)).expect("open asset");
        ask(
            "mesh_doc_command",
            &format!(
                r#"{{"name":"{asset_name}","command":[{{"command":"set_slot","name":"wood","maps":{{"albedo":"{}","normal":"{}","ao":"{}","roughness":"{}","metallic":"{}"}}}},{{"command":"set_part","name":"body","mesh":"{mesh_name}","slot":"wood"}}]}}"#,
                albedo.display(),
                normal.display(),
                ao.display(),
                rough.display(),
                metal.display()
            ),
        )
        .expect("asset setup");
        let asset_snap = view_snapshot(asset_name).expect("asset snapshot");
        assert_eq!(asset_snap.kind, "asset");
        assert!(asset_snap.texture.is_some());
        assert!(asset_snap.normal_map.is_some());
        assert!(asset_snap.ao_map.is_some());
        assert!(asset_snap.roughness_map.is_some());
        assert!(asset_snap.metallic_map.is_some());
        assert_eq!(asset_snap.face_uvs.len(), asset_snap.faces.len());

        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{asset_name}"}}"#));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{mesh_name}"}}"#));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_built_orm_sibling_fills_the_maps_and_slot_tints_recolour_the_masked_albedo() {
        let dir = std::env::temp_dir().join(
            format!("genos-snapshot-tint-{}-{:?}", std::process::id(), std::thread::current().id())
                .replace(['(', ')'], ""),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let write_png = |file: &str, rgba: [u8; 4]| {
            let bgra = [rgba[2], rgba[1], rgba[0], rgba[3]].repeat(4);
            let path = dir.join(file);
            std::fs::write(&path, genos_debug::png::encode_png(2, 2, &bgra)).expect("png");
            path
        };
        let albedo = write_png("kit_albedo.png", [200, 200, 200, 255]);
        let _orm = write_png("kit_orm.png", [255, 140, 0, 255]);
        let mask = write_png("kit_tint_mask.png", [255, 0, 0, 255]);

        let mesh_name = "snapshot-tint-mesh";
        let asset_name = "snapshot-tint-asset";
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{mesh_name}"}}"#));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{asset_name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{mesh_name}","native":{{"primitive":{{"kind":"cuboid","size":[1,1,1]}}}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{mesh_name}","command":{{"command":"project_uvs","projection":"box","size":1}}}}"#)).expect("uv");
        ask("mesh_doc_command", &format!(r#"{{"name":"{mesh_name}","command":{{"command":"set_texture","path":"{}"}}}}"#, albedo.display())).expect("tex");
        let native = view_snapshot(mesh_name).expect("native snapshot");
        let channel = |map: &Option<Arc<SnapshotTexture>>| map.as_ref().map(|m| m.rgba[0]);
        assert_eq!(channel(&native.ao_map), Some(255), "AO from the ORM red channel");
        assert_eq!(channel(&native.roughness_map), Some(140), "roughness from green");
        assert_eq!(channel(&native.metallic_map), Some(0), "metallic from blue");

        ask("mesh_doc_open", &format!(r#"{{"name":"{asset_name}","asset":true}}"#)).expect("open asset");
        let slot = |tints: &str| {
            format!(
                r#"{{"name":"{asset_name}","command":[{{"command":"set_slot","name":"gear","maps":{{"albedo":"{}","tint_mask":"{}"}},"tints":{tints}}},{{"command":"set_part","name":"body","mesh":"{mesh_name}","slot":"gear"}}]}}"#,
                albedo.display(),
                mask.display()
            )
        };
        ask("mesh_doc_command", &slot("[[1,0,0]]")).expect("tinted slot");
        let tinted = view_snapshot(asset_name).expect("asset snapshot");
        assert_eq!(tinted.texture.as_ref().map(|t| t.rgba[0..3].to_vec()), Some(vec![200, 0, 0]), "the R channel's tint keeps red only");
        ask("mesh_doc_command", &slot("[]")).expect("untinted slot");
        let plain = view_snapshot(asset_name).expect("asset snapshot");
        assert_eq!(plain.texture.as_ref().map(|t| t.rgba[0..3].to_vec()), Some(vec![200, 200, 200]), "no tints, no change");

        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{asset_name}"}}"#));
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{mesh_name}"}}"#));
        let _ = std::fs::remove_dir_all(dir);
    }
}
