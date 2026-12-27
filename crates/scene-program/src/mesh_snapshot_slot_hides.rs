//! Slot hides on the dressed soldier (`assets/source/soldier/dressed_cage.gmesh`,
//! `docs/systems/slot-hides-and-shapes.md`). Without the Git LFS bytes the
//! file is a pointer and the test returns at once.
//!
//! - For every slot, the viewer's filter (`MeshSnapshot::worn`, which the CPU
//!   fill and the GPU skinning both draw from) hides the same faces as
//!   `Mesh::hidden_faces` with that slot switched off (`none`), outside the
//!   slot's own parts.
//! - Every face an option hides lies under that option's own garment: a ray
//!   along the normal of one of its corners meets the garment within
//!   `REACH`. A region shared by two garments (the torso under the coat and
//!   the trousers) or a garment's cover kept on another slot (the whole leg
//!   on the boots) fails this: with the coat and the trousers off, the skin
//!   stayed hidden.
//! - With every clothing slot off, the viewer draws every body face.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::collections::{BTreeMap, BTreeSet};

use super::{view_open_file, view_snapshot};

const PATH: &str = "assets/source/soldier/dressed_cage.gmesh";
/// Metres along a corner normal within which the hiding garment must be (`soldier_s3b/binding.json` `COVER_REACH` plus a margin).
const REACH: f32 = 0.06;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Distance along `d` from `o` to triangle `t`, when it is hit.
fn ray_triangle(origin: [f32; 3], dir: [f32; 3], tri: [[f32; 3]; 3]) -> Option<f32> {
    let (edge1, edge2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let across = cross(dir, edge2);
    let det = dot(edge1, across);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let from = sub(origin, tri[0]);
    let bary_u = inv * dot(from, across);
    let up = cross(from, edge1);
    let bary_v = inv * dot(dir, up);
    let at = inv * dot(edge2, up);
    (bary_u >= 0.0 && bary_v >= 0.0 && bary_u + bary_v <= 1.0 && at > 0.0).then_some(at)
}

fn idx(at: u32) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

#[test]
fn a_slot_switched_off_shows_the_faces_its_option_hid_and_each_hidden_face_is_under_its_own_garment() {
    let full = genos_scene_lib::repo_root().join(PATH);
    let Ok(bytes) = std::fs::read(&full) else { return };
    if bytes.starts_with(b"version https://git-lfs") {
        return;
    }
    let mesh = genos_meshkernel::binary::decode_mesh(&bytes).expect("the soldier decodes");
    let name = view_open_file(PATH).expect("the soldier opens");
    let snapshot = view_snapshot(&name).expect("snapshot");
    let at: BTreeMap<u64, u32> = mesh.model.faces.keys().enumerate().map(|(i, id)| (*id, u32::try_from(i).expect("face count"))).collect();
    assert!(snapshot.faces.len() >= at.len(), "the document's faces come first, then the held weapon's: {} against {}", snapshot.faces.len(), at.len());
    let part_faces = |parts: &[String]| -> BTreeSet<u32> { parts.iter().flat_map(|p| snapshot.part_faces.get(p).into_iter().flatten().copied()).collect() };

    // The parts of options a slot does not wear are not drawn either way (the
    // top's other options); only regions are compared.
    let unworn: BTreeSet<u32> = snapshot
        .slots
        .iter()
        .flat_map(|s| s.options.iter().zip(&s.option_parts).filter(|(o, _)| s.active.as_ref() != Some(*o)).flat_map(|(_, parts)| part_faces(parts)))
        .collect();

    // The kernel and the viewer agree with each slot off, on the hidden
    // regions and on the slot shapes (a slot's `none` effects too).
    let mut failures = Vec::new();
    for slot in &snapshot.slots {
        let own = part_faces(&slot.option_parts.concat());
        let off = BTreeMap::from([(slot.name.clone(), "none".to_owned())]);
        let kernel: BTreeSet<u32> = mesh.hidden_faces(&off).iter().filter_map(|f| at.get(f).copied()).filter(|f| !own.contains(f) && !unworn.contains(f)).collect();
        let (viewer, weights) = snapshot.worn(&BTreeMap::new(), &BTreeSet::from([slot.name.clone()]));
        // The held weapon's faces come after the document's; its attachment options hide some of them.
        let viewer: BTreeSet<u32> = viewer.into_iter().filter(|f| !own.contains(f) && !unworn.contains(f) && idx(*f) < at.len()).collect();
        if kernel != viewer {
            failures.push(format!("{} off: kernel hides {} faces, the viewer {}", slot.name, kernel.len(), viewer.len()));
        }
        let kernel_shapes: BTreeSet<String> = mesh.shape_weights(&off).into_iter().filter(|(_, w)| *w > 0.0).map(|(n, _)| n).collect();
        let viewer_shapes: BTreeSet<String> = weights.into_iter().filter(|(_, w)| *w > 0.0).map(|(n, _)| n).collect();
        if kernel_shapes != viewer_shapes {
            failures.push(format!("{} off: kernel shapes {kernel_shapes:?}, the viewer {viewer_shapes:?}", slot.name));
        }
    }

    // Each hidden face lies under its own option's garment.
    let positions = &snapshot.positions;
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for face in &snapshot.faces {
        for k in 1..face.len().saturating_sub(1) {
            let (a, b, c) = (positions[idx(face[0])], positions[idx(face[k])], positions[idx(face[k + 1])]);
            let n = cross(sub(b, a), sub(c, a));
            for v in [face[0], face[k], face[k + 1]] {
                for (s, x) in normals[idx(v)].iter_mut().zip(n) {
                    *s += x;
                }
            }
        }
    }
    for n in &mut normals {
        let l = dot(*n, *n).sqrt().max(1e-20);
        for x in n.iter_mut() {
            *x /= l;
        }
    }
    for slot in &snapshot.slots {
        let Some(option) = slot.active.as_deref() else { continue };
        let hides = slot.hides_of(option);
        if hides.is_empty() {
            continue;
        }
        let garment: Vec<[[f32; 3]; 3]> = part_faces(slot.parts_of(option))
            .iter()
            .flat_map(|f| {
                let face = &snapshot.faces[idx(*f)];
                (1..face.len() - 1).map(move |k| [positions[idx(face[0])], positions[idx(face[k])], positions[idx(face[k + 1])]])
            })
            .collect();
        let boxes: Vec<([f32; 3], [f32; 3])> = garment
            .iter()
            .map(|t| {
                let lo = [0, 1, 2].map(|k| t[0][k].min(t[1][k]).min(t[2][k]) - REACH);
                let hi = [0, 1, 2].map(|k| t[0][k].max(t[1][k]).max(t[2][k]) + REACH);
                (lo, hi)
            })
            .collect();
        for region in hides {
            let faces: BTreeSet<u32> = part_faces(std::slice::from_ref(region)).into_iter().filter(|f| !unworn.contains(f)).collect();
            let bare = faces
                .iter()
                .filter(|f| {
                    !snapshot.faces[idx(**f)].iter().any(|v| {
                        let (o, d) = (positions[idx(*v)], normals[idx(*v)]);
                        garment.iter().zip(&boxes).any(|(t, (lo, hi))| (0..3).all(|k| o[k] >= lo[k] && o[k] <= hi[k]) && ray_triangle(o, d, *t).is_some_and(|h| h < REACH))
                    })
                })
                .count();
            if bare > 0 {
                failures.push(format!("{}: {bare} of {} faces of {region} are not under {}", slot.name, faces.len(), slot.parts_of(option).join("+")));
            }
        }
    }

    // The bare body: every clothing slot off.
    let clothing: BTreeSet<String> = snapshot.slots.iter().filter(|s| !s.option_hides.iter().all(Vec::is_empty)).map(|s| s.name.clone()).collect();
    let (hidden, _) = snapshot.worn(&BTreeMap::new(), &clothing);
    let body = part_faces(&["body".to_owned()]);
    let missing = body.iter().filter(|f| hidden.contains(f)).count();
    if missing > 0 {
        failures.push(format!("with {} off, {missing} of {} body faces are not drawn", clothing.iter().cloned().collect::<Vec<_>>().join(", "), body.len()));
    }
    let _ = crate::mesh_documents::run(None, "mesh_doc_close", &genos_mcp::json::parse(&format!(r#"{{"name":"{name}"}}"#)).expect("json"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The M4 (`assets/meshes/m4_rifle.json`) opened in the viewer draws the
/// active option of each of its mesh slots, with no note (#554).
#[test]
fn the_m4_rifle_opened_in_the_viewer_draws_each_attachment() {
    let path = "assets/meshes/m4_rifle.json";
    if std::fs::read_to_string(genos_scene_lib::repo_root().join(path)).map_or(true, |t| t.starts_with("version https://git-lfs")) {
        return;
    }
    let name = view_open_file(path).expect("the rifle opens");
    let snapshot = view_snapshot(&name).expect("snapshot");
    let mut drawn = Vec::new();
    for slot in &snapshot.slots {
        let Some(option) = slot.active.as_deref() else { continue };
        let faces: usize = slot.parts_of(option).iter().map(|p| snapshot.part_faces.get(p).map_or(0, Vec::len)).sum();
        assert_eq!(slot.note_of(option), "", "{}: {option}", slot.name);
        if faces > 0 {
            drawn.push(slot.name.clone());
        }
    }
    let _ = crate::mesh_documents::run(None, "mesh_doc_close", &genos_mcp::json::parse(&format!(r#"{{"name":"{name}"}}"#)).expect("json"));
    eprintln!("m4_rifle: attachments drawn in {}", drawn.join(", "));
    assert!(drawn.len() >= 3, "the rifle's attachments are drawn: {drawn:?}");
}
