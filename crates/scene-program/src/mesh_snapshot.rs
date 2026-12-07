//! What the editor's mesh viewer reads from the open documents: a revision to
//! poll and a snapshot to draw. Nothing here edits a document.
//!
//! A document is a native mesh, a mesh asset (its parts are native meshes), or
//! a mesh-workbench workspace the program opened. A native mesh keeps its seams
//! and an asset gathers its parts; a workspace is read from its `project.json`.

use std::collections::BTreeMap;

use genos_meshcheck::Model;
use crate::placed::{narrow, narrow_one};
use genos_scene::{MeshSnapshot, SnapshotBone, SnapshotCheck, SnapshotCheckpoint, SnapshotClip, SnapshotPose, SnapshotSlot, SnapshotTexture};

use crate::mesh_documents::tools::{ASSETS, NATIVE, OPEN};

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
    let native = lock(&NATIVE).as_ref().filter(|store| store.holds(name)).map(|store| store.revision(name).ok());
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
    let mut snapshot = MeshSnapshot { name: name.to_owned(), ..MeshSnapshot::default() };
    let mut models: Vec<(Model, Vec<[u64; 2]>)> = Vec::new();
    // Each lookup below ends its lock before the next begins: an asset reads
    // the native store while it holds the asset store.
    let native_has = lock(&NATIVE).as_ref().is_some_and(|store| store.holds(name));
    let assets_has = !native_has && lock(&ASSETS).as_ref().is_some_and(|store| store.holds(name));
    if native_has {
        let native = lock(&NATIVE);
        let store = native.as_ref().ok_or("no native store")?;
        snapshot.kind = "native".into();
        snapshot.revision = store.revision(name)?;
        let mesh = store.value(name)?;
        let faces = add(&mut snapshot, &mesh.model, &mesh.seams());
        dress(&mut snapshot, mesh, &faces);
        snapshot.checks = checks(&[(mesh.model.clone(), Vec::new())]);
        return Ok(snapshot);
    } else if assets_has {
        // The same order `run` takes them in.
        let native = lock(&NATIVE);
        let assets = lock(&ASSETS);
        let store = assets.as_ref().ok_or("no asset store")?;
        snapshot.kind = "asset".into();
        snapshot.revision = store.revision(name)?;
        for part in &store.value(name)?.parts {
            let mesh = native
                .as_ref()
                .filter(|held| held.holds(&part.mesh))
                .map(|held| held.value(&part.mesh))
                .transpose()?
                .ok_or_else(|| format!("{name}'s part {} draws {}, which is not an open native mesh", part.name, part.mesh))?;
            models.push((mesh.model.clone(), mesh.seams()));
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
    for (vertex, influences) in &model.weights {
        let Some(slot) = at.get(vertex).map(|found| *found as usize).filter(|found| *found >= base) else {
            continue;
        };
        let heaviest = influences
            .iter()
            .filter_map(|item| model.bones.iter().position(|bone| bone.name == item.bone).map(|found| (found, item.weight)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((found, weight)) = heaviest {
            snapshot.weights[slot] = Some((index(first_bone + found), narrow_one(weight)));
        }
    }
    placed
}

/// What a native document adds to its faces: part colours, the texture and
/// its UVs, the clothing slots with each alternative's faces, and the clips.
/// `faces` is where `add` put each face id.
fn dress(snapshot: &mut MeshSnapshot, mesh: &genos_meshkernel::Mesh, faces: &BTreeMap<u64, u32>) {
    let colours = mesh.face_colors();
    snapshot.face_colors = faces.keys().map(|id| colours.get(id).copied().map(narrow)).collect();
    let texture = mesh.texture.as_deref().and_then(texture);
    let uvs: Option<Vec<Vec<[f32; 2]>>> = texture.as_ref().and_then(|_| {
        faces
            .keys()
            .map(|id| {
                let corners = mesh.model.faces.get(id)?;
                let mapped = mesh.model.uvs.get(id)?;
                corners.iter().map(|v| mapped.get(v).map(|uv| [narrow_one(uv[0]), narrow_one(uv[1])])).collect()
            })
            .collect()
    });
    if let Some(uvs) = uvs {
        snapshot.face_uvs = uvs;
        snapshot.texture = texture;
    }
    let mut slots: Vec<&genos_meshkernel::layers::Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        for part in &slot.all_parts() {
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
        });
    }
    snapshot.clips = mesh
        .clips()
        .into_iter()
        .map(|clip| SnapshotClip { name: clip.name.clone(), duration: narrow_one(clip.duration) })
        .collect();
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

/// The longest side the viewer keeps of a texture: its picture is at most
/// 800 pixels across, so a larger image only costs memory.
const VIEW_TEXTURE: u32 = 1024;

/// The one decoded texture kept: its path, the file's modified time, the image.
type KeptTexture = (String, Option<std::time::SystemTime>, std::sync::Arc<SnapshotTexture>);

/// The decoded image at `path`, halved until it fits [`VIEW_TEXTURE`]. One
/// image is kept, by path and modified time, so a snapshot per edit does not
/// decode it again and a new bake is read again.
fn texture(path: &str) -> Option<std::sync::Arc<SnapshotTexture>> {
    static KEPT: std::sync::Mutex<Option<KeptTexture>> = std::sync::Mutex::new(None);
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut kept = lock(&KEPT);
    if let Some((_, _, image)) = kept.as_ref().filter(|(at, when, _)| at == path && *when == modified) {
        return Some(image.clone());
    }
    let image = std::fs::read(path).ok().and_then(|bytes| genos_load::decode_image(&bytes).ok())?;
    let (mut width, mut height, mut rgba) = (image.width, image.height, image.pixels);
    while width.max(height) > VIEW_TEXTURE && width % 2 == 0 && height % 2 == 0 {
        (rgba, width, height) = (halve(&rgba, width, height), width / 2, height / 2);
    }
    let made = std::sync::Arc::new(SnapshotTexture { path: path.to_owned(), width, height, rgba });
    *kept = Some((path.to_owned(), modified, made.clone()));
    Some(made)
}

/// The image at half size, each pixel the mean of four.
fn halve(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (Ok(w), Ok(h)) = (usize::try_from(width), usize::try_from(height)) else { return Vec::new() };
    let mut out = Vec::with_capacity(w * h);
    for row in (0..h).step_by(2) {
        for column in (0..w).step_by(2) {
            for channel in 0..4 {
                let at = |r: usize, c: usize| u16::from(rgba.get((r * w + c) * 4 + channel).copied().unwrap_or(0));
                let sum = at(row, column) + at(row, column + 1) + at(row + 1, column) + at(row + 1, column + 1);
                out.push(u8::try_from(sum / 4).unwrap_or(u8::MAX));
            }
        }
    }
    out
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
    let posed = mesh.sample_clip(clip, f64::from(time), true)?;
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
    Ok(SnapshotPose { positions, bones })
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

/// Open the saved document at `path` (from the repository root, or absolute)
/// as a native document named after the file, and reply with that name. A
/// document already open by that name is left as it is.
///
/// # Errors
/// The file does not load as a mesh document.
pub fn view_open_file(path: &str) -> Result<String, String> {
    use genos_mcp::json::{object, string};
    let full = genos_scene_lib::repo_root().join(path);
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
        assert_eq!(turned.positions.len(), snapshot.positions.len());
        assert_ne!(rest.positions, turned.positions, "half way through the clip the box has turned");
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
}
