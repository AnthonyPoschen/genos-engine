//! Meshes a character holds by socket (animation plan stage 5).
//!
//! One rule places every held mesh: a slot option that shows another mesh is
//! held by the holder's socket named for the slot, and the held mesh's
//! `grip_r` socket goes there (its origin, when it has no `grip_r`). The
//! character's `weapon` slot holds a weapon by its `weapon` socket; the
//! weapon's own slots (`optic`, `foregrip`, `magazine`) hold its attachments
//! by its sockets of those names ([`genos_scene::attach`]). A socket's
//! position is in its document's rest pose, on a bone or not.
//!
//! The held weapon moves with the character socket's bone. Its other sockets
//! (`foregrip_l`, `muzzle`) become sockets on that bone, and an attachment's
//! socket of the same name wins, so off-hand IK reaches the foregrip of the
//! weapon and the grip it holds now. The viewer draws every weapon option
//! with its default attachments, skinned whole to the bone, and shows the
//! one worn; a game reads [`Held::world`] after the animator's tick.

use std::collections::BTreeMap;
use std::path::Path;

use genos_meshkernel::layers::Target;
use genos_meshkernel::links::Socket;
use genos_meshkernel::Mesh;
use genos_scene::attach::{Attachment, Frame};
use genos_scene::{Quat, Vec3};

/// The character's socket a held mesh's grip goes to.
pub const HOLD_SOCKET: &str = "weapon";
/// The held mesh's socket that goes to its holder's socket.
pub const GRIP_SOCKET: &str = "grip_r";

/// An attachment on a held mesh: the active option of one of the held mesh's
/// own slots, and where its frame sits in the held mesh's frame.
#[derive(Clone, Debug)]
pub struct Attached {
    pub slot: String,
    pub option: String,
    pub mesh: Mesh,
    pub local: Frame,
}

/// Options the viewer shows instead of the document's active ones, by
/// document, then slot. Seeing a weapon in the viewer does not edit the document.
static WEARING: std::sync::Mutex<BTreeMap<String, BTreeMap<String, String>>> = std::sync::Mutex::new(BTreeMap::new());

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One mesh option of one slot, placed on the character.
#[derive(Clone, Debug)]
pub struct Held {
    pub slot: String,
    pub option: String,
    /// The held document's path, from the project root.
    pub path: String,
    pub mesh: Mesh,
    /// The character's bone that holds it.
    pub bone: String,
    /// Where the held mesh's own frame sits on that bone (joint index unset).
    pub attachment: Attachment,
    /// The bone's frame in the character's rest pose.
    pub bone_rest: Frame,
    /// The held mesh's attachments: its own slots' active options.
    pub attachments: Vec<Attached>,
}

impl Held {
    /// The held mesh's frame in the character's rest pose.
    #[must_use]
    pub fn rest(&self) -> Frame {
        self.attachment.rest(self.bone_rest)
    }

    /// The held mesh's frame in model space, given each joint's model-space
    /// rotation and position and the bone's slot among them.
    #[must_use]
    pub fn world(&self, frames: &[(Quat, Vec3)], slot: usize) -> Option<Frame> {
        Attachment { joint: slot, ..self.attachment }.world(frames)
    }

    /// The held mesh's own sockets, except the grip, as offsets on the
    /// holding bone (what `Animator::set_socket` takes): IK targets.
    #[must_use]
    pub fn sockets(&self) -> Vec<(String, Vec3)> {
        let mut out: Vec<(String, Vec3)> = self.mesh.links.sockets.iter().filter(|s| s.name != GRIP_SOCKET).map(|s| (s.name.clone(), self.attachment.offset_of(vec3(s.position)))).collect();
        // An attachment's socket (a vertical grip's foregrip_l) wins over the weapon's.
        for attached in &self.attachments {
            for s in attached.mesh.links.sockets.iter().filter(|s| s.name != GRIP_SOCKET) {
                let at = self.attachment.offset_of(attached.local.point(vec3(s.position)));
                out.retain(|(name, _)| *name != s.name);
                out.push((s.name.clone(), at));
            }
        }
        out
    }
}

fn vec3(p: [f64; 3]) -> Vec3 {
    Vec3::new(genos_math::f32_from_f64(p[0]), genos_math::f32_from_f64(p[1]), genos_math::f32_from_f64(p[2]))
}

fn frame(socket: &Socket) -> Frame {
    let q = crate::rig_bridge::euler_quat(socket.rotation);
    let f = genos_math::f32_from_f64;
    Frame::new(Quat::new(f(q[1]), f(q[2]), f(q[3]), f(q[0])), vec3(socket.position))
}

/// Where a mesh held by `socket` sits in the holder's frame: its `grip_r`
/// socket on `socket`, or its origin when it has none.
fn held_by(socket: &Socket, held: &Mesh) -> Frame {
    let grip = held.links.sockets.iter().find(|s| s.name == GRIP_SOCKET).map_or(Frame::IDENTITY, frame);
    frame(socket).then(grip.inverse())
}

/// The active option of each of `holder`'s slots that shows a mesh, read from
/// `root` and held by `holder`'s socket named for the slot.
fn attachments(holder: &Mesh, path: &str, root: &Path, problems: &mut Vec<String>) -> Vec<Attached> {
    let mut out = Vec::new();
    for slot in holder.slots.values() {
        let Some(option) = slot.active.as_deref().and_then(|a| slot.option(a)) else { continue };
        let Target::Mesh(reference) = &option.target else { continue };
        let Some(socket) = holder.links.sockets.iter().find(|s| s.name == slot.name) else {
            problems.push(format!("{path}: slot {} has no socket of its name", slot.name));
            continue;
        };
        match std::fs::read_to_string(root.join(&reference.path)).map_err(|e| e.to_string()).and_then(|t| Mesh::load_text(&t)) {
            Ok(mesh) => out.push(Attached { slot: slot.name.clone(), option: option.name.clone(), local: held_by(socket, &mesh), mesh }),
            Err(e) => problems.push(format!("{path} slot {}: {}: {e}", slot.name, reference.path)),
        }
    }
    out
}

/// The option the viewer shows in `slot` of document `name`: its own choice,
/// else the document's active option.
#[must_use]
pub fn worn(name: &str, mesh: &Mesh, slot: &str) -> Option<String> {
    let chosen = lock(&WEARING).get(name).and_then(|w| w.get(slot)).cloned();
    let known = mesh.slots.get(slot)?;
    if chosen.as_deref() == Some("none") && known.optional {
        return None;
    }
    chosen.filter(|o| known.option(o).is_some()).or_else(|| known.active.clone())
}

/// What the viewer shows in each slot of document `name` that it has chosen.
#[must_use]
pub fn wearing(name: &str) -> BTreeMap<String, String> {
    lock(&WEARING).get(name).cloned().unwrap_or_default()
}

/// Show `option` in `slot` of document `name` in the viewer: the drawn
/// weapon, its hand poses, its IK targets and the sockets and clip sets its
/// option gives; `none` takes an optional slot's option off. The document
/// is not edited.
///
/// # Errors
/// A native document by that name is not open, or it has no such slot or option.
pub fn view_wear(name: &str, slot: &str, option: &str) -> Result<(), String> {
    let native = lock(&crate::mesh_documents::tools::NATIVE);
    let store = native.as_ref().filter(|s| s.holds(name)).ok_or_else(|| format!("{name} is not an open native mesh"))?;
    let mesh = store.value(name)?;
    let known = mesh.slots.get(slot).ok_or_else(|| format!("{name} has no slot {slot}"))?;
    // `none` takes an optional slot's option off (a plate carrier, a coat).
    if known.option(option).is_none() && !(option == "none" && known.optional) {
        return Err(format!("slot {slot} has no option {option}; it has {}", known.options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    lock(&WEARING).entry(name.to_owned()).or_default().insert(slot.to_owned(), option.to_owned());
    Ok(())
}

/// Every mesh option of `character`'s slots, read from `root` and placed by
/// its grip on the character's socket named for the slot ([`HOLD_SOCKET`] for
/// the weapon), with the option's own attachments. Also what could not be
/// placed, by name: a missing file, socket or bone.
#[must_use]
pub fn held_meshes(character: &Mesh, root: &Path) -> (Vec<Held>, Vec<String>) {
    let mut held = Vec::new();
    let mut problems = Vec::new();
    let mut slots: Vec<_> = character.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        for option in &slot.options {
            let Target::Mesh(reference) = &option.target else { continue };
            let what = format!("slot {} option {}", slot.name, option.name);
            let Some(socket) = character.links.sockets.iter().find(|s| s.name == slot.name) else {
                problems.push(format!("{what}: the character has no {} socket to hold it", slot.name));
                continue;
            };
            let Some(bone) = socket.bone.as_ref().and_then(|b| character.model.bones.iter().find(|x| &x.name == b)) else {
                problems.push(format!("{what}: the {} socket is on no bone of the character", slot.name));
                continue;
            };
            let read = std::fs::read_to_string(root.join(&reference.path)).map_err(|e| e.to_string()).and_then(|t| Mesh::load_text(&t));
            let mesh = match read {
                Ok(mesh) => mesh,
                Err(e) => {
                    problems.push(format!("{what}: {}: {e}", reference.path));
                    continue;
                }
            };
            if !mesh.links.sockets.iter().any(|s| s.name == GRIP_SOCKET) {
                problems.push(format!("{what}: {} has no {GRIP_SOCKET} socket", reference.path));
                continue;
            }
            let bone_rest = Frame::new(Quat::IDENTITY, vec3(bone.position));
            let local = bone_rest.inverse().then(held_by(socket, &mesh));
            held.push(Held {
                slot: slot.name.clone(),
                option: option.name.clone(),
                path: reference.path.clone(),
                bone: bone.name.clone(),
                attachment: Attachment { joint: 0, local },
                bone_rest,
                attachments: attachments(&mesh, &reference.path, root, &mut problems),
                mesh,
            });
        }
    }
    (held, problems)
}

/// The name the viewer's slot drawer hides a held mesh's faces by.
#[must_use]
pub fn part_key(held: &Held) -> String {
    format!("{}/{}", held.slot, held.option)
}

/// Add every held mesh to `snapshot` at its rest place, skinned whole to its
/// bone, with its part colours, and list it as its option's part. Returns how many,
/// and what could not be placed.
pub fn dress(snapshot: &mut genos_scene::MeshSnapshot, character: &Mesh) -> (usize, Vec<String>) {
    let (held, problems) = held_meshes(character, &genos_scene_lib::repo_root());
    for one in &held {
        let Some(bone) = character.model.bones.iter().position(|b| b.name == one.bone) else { continue };
        let joint = u16::try_from(bone).unwrap_or(u16::MAX);
        let place = one.rest();
        let mut faces = Vec::new();
        append(snapshot, &one.mesh, place, joint, &mut faces);
        for attached in &one.attachments {
            append(snapshot, &attached.mesh, place.then(attached.local), joint, &mut faces);
        }
        let key = part_key(one);
        if let Some(slot) = snapshot.slots.iter_mut().find(|s| s.name == one.slot) {
            if let Some(i) = slot.options.iter().position(|o| *o == one.option) {
                if let Some(parts) = slot.option_parts.get_mut(i) {
                    parts.push(key.clone());
                }
            }
        }
        snapshot.part_faces.insert(key, faces);
    }
    (held.len(), problems)
}

/// Append `mesh` placed by `place`, skinned whole to bone `joint`, with its
/// part colours and no UVs; push its face indices to `faces`.
fn append(snapshot: &mut genos_scene::MeshSnapshot, mesh: &Mesh, place: Frame, joint: u16, faces: &mut Vec<u32>) {
    let mut at = BTreeMap::new();
    for (id, p) in &mesh.model.vertices {
        let moved = place.point(vec3(*p));
        at.insert(*id, u32::try_from(snapshot.positions.len()).unwrap_or(u32::MAX));
        snapshot.positions.push([moved.x, moved.y, moved.z]);
        snapshot.weights.push(Some((u32::from(joint), 1.0)));
        snapshot.skin_influences.push(([joint, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }
    let colours = mesh.face_colors();
    for (id, corners) in &mesh.model.faces {
        let face: Vec<u32> = corners.iter().filter_map(|v| at.get(v).copied()).collect();
        if face.len() != corners.len() || face.len() < 3 {
            continue;
        }
        faces.push(u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX));
        snapshot.faces.push(face);
        if !snapshot.face_colors.is_empty() {
            snapshot.face_colors.push(colours.get(id).map(|c| c.map(genos_math::f32_from_f64)));
        }
        if !snapshot.face_uvs.is_empty() {
            // No UVs: the face draws in its part colour.
            snapshot.face_uvs.push(Vec::new());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
    use super::*;
    use crate::mesh_snapshot::{anim_params, view_pose, view_snapshot, ANIMATOR_CLIP};
    use genos_mcp::json::{self, Value};
    use genos_scene::SnapshotPose;

    fn ask(tool: &str, args: &str) -> Result<Value, String> {
        crate::mesh_documents::run(None, tool, &json::parse(args).expect("json")).expect("ours")
    }

    /// The mannequin open as `name`, holding the test rifle and pistol documents.
    /// `None` in a clone without the LFS bytes.
    pub(crate) fn mannequin(name: &str) -> Option<()> {
        let root = genos_scene_lib::repo_root();
        let file = root.join("assets/test/meshes/test_mannequin.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return None;
        }
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        Some(())
    }

    /// `p` (rest) moved by bone `bone`'s dual quaternion in `pose`.
    fn skin(pose: &SnapshotPose, bone: usize, point: [f32; 3]) -> [f32; 3] {
        let [real, dual] = pose.bone_dual_quats[bone];
        let turn = Quat::new(real[0], real[1], real[2], real[3]);
        let moved = turn.rotate(Vec3::new(point[0], point[1], point[2]));
        // The translation is 2 dual conj(real).
        let (dx, dy, dz, dw) = (dual[0], dual[1], dual[2], dual[3]);
        let (rx, ry, rz, rw) = (-real[0], -real[1], -real[2], real[3]);
        let shift = [2.0 * (dw * rx + dx * rw + dy * rz - dz * ry), 2.0 * (dw * ry - dx * rz + dy * rw + dz * rx), 2.0 * (dw * rz + dx * ry - dy * rx + dz * rw)];
        [moved.x + shift[0], moved.y + shift[1], moved.z + shift[2]]
    }

    fn gap(a: [f32; 3], b: [f32; 3]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    fn head(pose: &SnapshotPose, bone: &str) -> [f32; 3] {
        pose.bones.iter().find(|b| b.name == bone).map(|b| b.head).expect(bone)
    }

    fn posed(name: &str, params: &[(&str, f32)], time: f32) -> (SnapshotPose, Value) {
        anim_params(name, &params.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()).expect("params");
        let _ = view_pose(name, ANIMATOR_CLIP, 0.0).expect("start over");
        let pose = view_pose(name, ANIMATOR_CLIP, time).expect("pose");
        (pose, anim_params(name, &BTreeMap::new()).expect("state"))
    }

    fn ik_miss(state: &Value) -> f64 {
        state.get("ik").and_then(Value::as_array).and_then(|l| l.first()).and_then(|i| i.get("miss_m")).and_then(Value::as_f64).expect("the IK ran")
    }

    #[test]
    fn the_held_rifle_is_drawn_on_the_hand_and_follows_it_while_the_mannequin_walks_and_aims() {
        let name = "held-follow";
        if mannequin(name).is_none() {
            return;
        }
        let snapshot = view_snapshot(name).expect("snapshot");
        let held = snapshot.checks.iter().find(|c| c.name == "held").expect("a held check");
        assert!(held.ok, "{}", held.detail);
        let faces = snapshot.part_faces.get("weapon/test_rifle").expect("the rifle's faces");
        let pistol = snapshot.part_faces.get("weapon/test_pistol").expect("the pistol's faces");
        assert!(faces.len() > 300 && !pistol.is_empty(), "both weapons are drawn, each its option's part");
        let slot = snapshot.slots.iter().find(|s| s.name == "weapon").expect("weapon slot");
        assert_eq!(slot.parts_of("test_rifle"), ["weapon/test_rifle".to_owned()]);
        let weapon = snapshot.bones.iter().position(|b| b.name == "weapon").expect("weapon bone");
        let corner = snapshot.faces[usize::try_from(faces[0]).expect("index")][0];
        let (joints, weights) = snapshot.skin_influences[usize::try_from(corner).expect("index")];
        assert_eq!((usize::from(joints[0]), weights[0]), (weapon, 1.0), "the rifle is skinned whole to the weapon bone");
        // The rifle's grip in the rest pose: the mannequin's weapon socket.
        let grip = [-0.62259, 0.92494, 0.04306];
        let mut spread: Vec<f32> = Vec::new();
        let walk = [("speed", 1.4), ("aiming", 0.0), ("firing", 0.0), ("aim_pitch", 0.0), ("aim_yaw", 0.0)];
        let aim = [("speed", 1.4), ("aiming", 1.0), ("firing", 0.0), ("aim_pitch", 30.0), ("aim_yaw", -20.0)];
        let fire = [("speed", 3.8), ("aiming", 1.0), ("firing", 1.0), ("aim_pitch", 0.0), ("aim_yaw", 0.0)];
        for (params, label) in [(walk, "walking"), (aim, "walking and aiming"), (fire, "running and firing")] {
            for k in 1..=6u8 {
                let (pose, _) = posed(name, &params, f32::from(k) * 0.17);
                let wrist = head(&pose, "hand_r");
                spread.push(gap(skin(&pose, weapon, grip), wrist));
                let rest_corner = snapshot.positions[usize::try_from(corner).expect("index")];
                assert!(gap(skin(&pose, weapon, rest_corner), wrist) < 1.0, "{label}: the drawn rifle stays at the hand");
            }
        }
        let (low, high) = spread.iter().fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(*d), h.max(*d)));
        assert!(high - low < 0.01, "the grip stays within 1 cm of its place on the right wrist while walking and aiming: {low} to {high} m");
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    #[test]
    fn the_left_hand_reaches_the_held_rifle_foregrip_and_the_pistol_changes_the_grip_and_the_target() {
        let name = "held-swap";
        if mannequin(name).is_none() {
            return;
        }
        let aim = [("speed", 1.4), ("aiming", 1.0), ("aim_pitch", 10.0), ("hold", 1.0), ("grip", 1.0)];
        let (rifle, state) = posed(name, &aim, 1.1);
        assert!(ik_miss(&state) < 1e-3, "the left wrist is on the rifle's foregrip: {state:?}");
        let character = {
            let native = crate::mesh_documents::tools::NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            native.as_ref().expect("store").value(name).expect("mannequin").clone()
        };
        let (held, problems) = held_meshes(&character, &genos_scene_lib::repo_root());
        assert!(problems.is_empty(), "{problems:?}");
        let weapon = rifle.bones.iter().position(|b| b.name == "weapon").expect("weapon bone");
        let one = held.iter().find(|h| h.option == "test_rifle").expect("the rifle");
        // The fitted foregrip's foregrip_l wins over the rifle's own (the handguard's).
        let fore = one.attachments.iter().find(|a| a.slot == "foregrip").and_then(|a| a.mesh.links.sockets.iter().find(|s| s.name == "foregrip_l").map(|s| a.local.point(vec3(s.position)))).expect("the fitted foregrip's foregrip_l");
        let at = one.rest().point(fore);
        let target = skin(&rifle, weapon, [at.x, at.y, at.z]);
        assert!(gap(head(&rifle, "hand_l"), target) < 1e-3, "the left wrist is on the fitted foregrip's foregrip_l");
        assert_eq!(one.attachments.len(), 5, "the rifle holds its default optic, muzzle, foregrip, rail and magazine");
        // The bore points where the weapon bone points; the aim test holds that bone on the aim.
        let muzzle = one.mesh.links.sockets.iter().find(|s| s.name == "muzzle").expect("a muzzle");
        let tip = one.rest().point(vec3(muzzle.position));
        let breech = one.rest().point(vec3([muzzle.position[0], muzzle.position[1], 0.0]));
        let (tip, breech) = (skin(&rifle, weapon, [tip.x, tip.y, tip.z]), skin(&rifle, weapon, [breech.x, breech.y, breech.z]));
        let bone = rifle.bones.iter().find(|b| b.name == "weapon").expect("weapon bone");
        let along = |a: [f32; 3], b: [f32; 3]| {
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            d.map(|c| c / n)
        };
        let (barrel_dir, pointing) = (along(breech, tip), along(bone.head, bone.tail.expect("tail")));
        let off = (barrel_dir[0] * pointing[0] + barrel_dir[1] * pointing[1] + barrel_dir[2] * pointing[2]).clamp(-1.0, 1.0).acos().to_degrees();
        assert!(off < 5.0, "the rifle's bore is {off} degrees off the weapon bone's aim");
        view_wear(name, "weapon", "test_pistol").expect("wear the pistol");
        let (pistol, state) = posed(name, &aim, 1.1);
        assert!(ik_miss(&state) < 1e-3, "the left wrist is on the pistol's foregrip: {state:?}");
        let moved = gap(head(&rifle, "hand_l"), head(&pistol, "hand_l"));
        assert!(moved > 0.05, "the off hand goes to the pistol's foregrip, {moved} m from the rifle's");
        let tip = |pose: &SnapshotPose| pose.bones.iter().find(|b| b.name == "ring_3_r").and_then(|b| b.tail).expect("ring fingertip");
        assert!(gap(tip(&rifle), tip(&pistol)) > 0.002, "the right hand takes the pistol grip: {} m", gap(tip(&rifle), tip(&pistol)));
        // Aiming, each weapon has its own stance (the rifle's bladed, the
        // pistol's square); carrying, the legs do not change with the weapon.
        let carry = [("speed", 1.4), ("aiming", 0.0), ("hold", 1.0), ("grip", 1.0)];
        let (pistol_carry, _) = posed(name, &carry, 1.1);
        view_wear(name, "weapon", "test_rifle").expect("wear the rifle");
        let (rifle_carry, _) = posed(name, &carry, 1.1);
        for bone in ["thigh_l", "shin_r", "spine"] {
            assert_eq!(head(&rifle_carry, bone), head(&pistol_carry, bone), "{bone} does not change with the weapon");
        }
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }
}
