//! What the editor's mesh viewer reads from the open documents: a revision to
//! poll and a snapshot to draw. Nothing here edits a document.
//!
//! A document is a native mesh, a mesh asset (its parts are native meshes), or
//! a mesh-workbench workspace the program opened. A native mesh keeps its seams
//! and an asset gathers its parts; a workspace is read from its `project.json`.

use std::collections::BTreeMap;

use genos_meshcheck::Model;
use crate::placed::{narrow, narrow_one};
use genos_scene::{MeshSnapshot, SnapshotBone, SnapshotCheck};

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
        models.push((mesh.model.clone(), mesh.seams()));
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

/// Append `model`: its vertices, faces, seams, bones and each vertex's heaviest influence.
fn add(snapshot: &mut MeshSnapshot, model: &Model, seams: &[[u64; 2]]) {
    let base = snapshot.positions.len();
    let mut at: BTreeMap<u64, u32> = BTreeMap::new();
    for (id, point) in &model.vertices {
        at.insert(*id, index(snapshot.positions.len()));
        snapshot.positions.push(narrow(*point));
        snapshot.weights.push(None);
    }
    for corners in model.faces.values() {
        let face: Vec<u32> = corners.iter().filter_map(|id| at.get(id).copied()).collect();
        if face.len() == corners.len() && face.len() >= 3 {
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
}
