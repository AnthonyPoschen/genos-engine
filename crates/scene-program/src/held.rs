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
//!
//! The same rule draws a weapon document's own attachments in the viewer
//! ([`dress`]): every option of each mesh slot, at its socket, with the maps
//! baked beside the attachment's document.

use std::collections::BTreeMap;
use std::path::Path;

use genos_meshkernel::layers::{SlotOption, Target};
use genos_meshkernel::links::Socket;
use genos_meshkernel::Mesh;
use genos_scene::attach::{Attachment, Frame};
use genos_scene::{Quat, Vec3};

/// The character's socket a held mesh's grip goes to.
pub const HOLD_SOCKET: &str = "weapon";
/// The held mesh's socket that goes to its holder's socket.
pub const GRIP_SOCKET: &str = "grip_r";

/// How many levels of held meshes below a document are read: an
/// attachment's own slots hold meshes too, and a loop of documents stops here.
pub const HOLD_DEPTH: usize = 4;

/// An attached mesh: the active option of one of a held mesh's slots, or of
/// one of that attachment's own slots, and where its frame sits in the held
/// mesh's frame.
#[derive(Clone, Debug)]
pub struct Attached {
    pub slot: String,
    pub option: String,
    /// The attached document's path, from the project root.
    pub path: String,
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

/// Where `held` sits when `character` holds it in slot `slot` by the one
/// rule: the holding bone's name and the held mesh's frame on that bone.
#[must_use]
pub fn hold_on(character: &Mesh, slot: &str, held: &Mesh) -> Option<(String, Frame)> {
    let socket = holder_socket(character, slot)?;
    let bone = socket.bone.as_ref().and_then(|b| character.model.bones.iter().find(|x| &x.name == b))?;
    let bone_rest = Frame::new(Quat::IDENTITY, vec3(bone.position));
    Some((bone.name.clone(), bone_rest.inverse().then(held_by(&socket, held))))
}

/// The mesh document at `path` under `root`.
fn read(root: &Path, path: &str) -> Result<Mesh, String> {
    std::fs::read_to_string(root.join(path)).map_err(|e| e.to_string()).and_then(|t| Mesh::load_text(&t))
}

/// One mesh option read and placed in its holder's frame.
struct Hold {
    path: String,
    mesh: Mesh,
    local: Frame,
}

/// The holder's socket `name` with what it wears (its active options), a
/// surface socket placed on its worn rest surface and on the bone that skins
/// its anchor most ([`genos_meshkernel::layers::resolved_sockets`]).
fn holder_socket(holder: &Mesh, name: &str) -> Option<Socket> {
    genos_meshkernel::layers::resolved_sockets(holder, &std::collections::BTreeMap::new()).into_iter().find(|s| s.name == name)
}

/// Option `option` of `holder`'s slot `slot`, read from `root` and placed in
/// `holder`'s frame by the one rule: its grip (or origin) on `holder`'s
/// socket named for the slot. `None` when the option does not show a mesh;
/// an error when there is no such socket or the file does not load.
fn hold(holder: &Mesh, slot: &str, option: &SlotOption, root: &Path) -> Option<Result<Hold, String>> {
    let Target::Mesh(reference) = &option.target else { return None };
    let Some(socket) = holder_socket(holder, slot) else {
        return Some(Err(format!("no socket named {slot} to hold {}", reference.path)));
    };
    Some(match read(root, &reference.path) {
        Ok(mesh) => Ok(Hold { path: reference.path.clone(), local: held_by(&socket, &mesh), mesh }),
        Err(e) => Err(format!("{} does not load: {e}", reference.path)),
    })
}

/// The active option of each of `holder`'s slots that shows a mesh, read from
/// `root` and held by `holder`'s socket named for the slot, then their own
/// slots' options, `depth` levels down. Every frame is in `holder`'s frame.
fn attachments(holder: &Mesh, path: &str, root: &Path, depth: usize, problems: &mut Vec<String>) -> Vec<Attached> {
    let mut out = Vec::new();
    for slot in holder.slots.values() {
        let Some(option) = slot.active.as_deref().and_then(|a| slot.option(a)) else { continue };
        match hold(holder, &slot.name, option, root) {
            None => {}
            Some(Err(e)) => problems.push(format!("{path} slot {}: {e}", slot.name)),
            Some(Ok(held)) => {
                if depth > 1 {
                    for deeper in attachments(&held.mesh, &held.path, root, depth - 1, problems) {
                        out.push(Attached { local: held.local.then(deeper.local), ..deeper });
                    }
                } else if holds_meshes(&held.mesh) {
                    problems.push(format!("{}: held meshes more than {HOLD_DEPTH} levels down are not read", held.path));
                }
                out.push(Attached { slot: slot.name.clone(), option: option.name.clone(), path: held.path, mesh: held.mesh, local: held.local });
            }
        }
    }
    out
}

/// `mesh` has a slot option that shows another mesh.
fn holds_meshes(mesh: &Mesh) -> bool {
    mesh.slots.values().flat_map(|s| &s.options).any(|o| matches!(o.target, Target::Mesh(_)))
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

/// The frame of socket `socket` on the option worn in `slot` of the open
/// native document `name` (the viewer's choice, else the active option), in
/// that document's frame, and the worn option's document path. The sight
/// line of an optic or of a mount that holds one (`docs/systems/scopes.md`).
///
/// # Errors
/// The document is not open, nothing is worn in the slot, the option shows no
/// mesh or does not load, or it has no such socket.
pub fn worn_socket(name: &str, slot: &str, socket: &str, root: &Path) -> Result<(String, Frame), String> {
    let native = lock(&crate::mesh_documents::tools::NATIVE);
    let store = native.as_ref().filter(|s| s.holds(name)).ok_or_else(|| format!("{name} is not an open native mesh"))?;
    let mesh = store.value(name)?;
    let option_name = worn(name, mesh, slot).ok_or_else(|| format!("{name}: nothing is worn in slot {slot}"))?;
    let option = mesh.slots.get(slot).and_then(|s| s.option(&option_name)).ok_or_else(|| format!("{name}: slot {slot} has no option {option_name}"))?;
    let held = hold(mesh, slot, option, root).ok_or_else(|| format!("{name}: option {option_name} of {slot} shows no mesh"))??;
    let at = held.mesh.links.sockets.iter().find(|s| s.name == socket).ok_or_else(|| format!("{}: no socket {socket}", held.path))?;
    Ok((held.path, held.local.then(frame(at))))
}

/// A socket of the open native document `name`, in its own frame.
///
/// # Errors
/// The document is not open or has no such socket.
pub fn own_socket(name: &str, socket: &str) -> Result<Frame, String> {
    let native = lock(&crate::mesh_documents::tools::NATIVE);
    let store = native.as_ref().filter(|s| s.holds(name)).ok_or_else(|| format!("{name} is not an open native mesh"))?;
    let mesh = store.value(name)?;
    mesh.links.sockets.iter().find(|s| s.name == socket).map(frame).ok_or_else(|| format!("{name}: no socket {socket}"))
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
            let Some(socket) = holder_socket(character, &slot.name) else {
                problems.push(format!("{what}: the character has no {} socket to hold it", slot.name));
                continue;
            };
            let Some(bone) = socket.bone.as_ref().and_then(|b| character.model.bones.iter().find(|x| &x.name == b)) else {
                problems.push(format!("{what}: the {} socket is on no bone of the character", slot.name));
                continue;
            };
            let mesh = match read(root, &reference.path) {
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
            let local = bone_rest.inverse().then(held_by(&socket, &mesh));
            held.push(Held {
                slot: slot.name.clone(),
                option: option.name.clone(),
                path: reference.path.clone(),
                bone: bone.name.clone(),
                attachment: Attachment { joint: 0, local },
                bone_rest,
                attachments: attachments(&mesh, &reference.path, root, HOLD_DEPTH - 1, &mut problems),
                mesh,
            });
        }
    }
    (held, problems)
}

/// The name the viewer's slot drawer hides a held mesh's faces by: its slot
/// and option.
#[must_use]
pub fn part_key(slot: &str, option: &str) -> String {
    format!("{slot}/{option}")
}

/// Add every mesh option of `doc`'s slots to `snapshot`, read from `root`
/// and placed by the one rule (its grip, else its origin, on `doc`'s socket
/// named for the slot), with the active options of its own slots
/// [`HOLD_DEPTH`] levels down. Each held document draws with its own maps
/// (read beside it) and part colours, skinned whole to the socket's bone
/// when `doc` has that bone, else fixed. Each option's faces are its part
/// in the slot drawer, so the drawer switches them; an option that cannot
/// be drawn gets a note there. Returns how many options are drawn, and what
/// could not be read.
pub fn dress(snapshot: &mut genos_scene::MeshSnapshot, name: &str, doc: &Mesh, root: &Path) -> (usize, Vec<String>) {
    dress_options(snapshot, Some(name), doc, root)
}

pub(crate) fn dress_options(snapshot: &mut genos_scene::MeshSnapshot, editor: Option<&str>, doc: &Mesh, root: &Path) -> (usize, Vec<String>) {
    let mut drawn = 0;
    let mut problems = Vec::new();
    let mut extra = Vec::new();
    let mut slots: Vec<_> = doc.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        for option in &slot.options {
            let mut notes = Vec::new();
            let mut faces = Vec::new();
            match hold(doc, &slot.name, option, root) {
                None => continue,
                Some(Err(e)) => notes.push(e),
                Some(Ok(held)) => {
                    let socket = holder_socket(doc, &slot.name);
                    let bone = socket.as_ref().and_then(|s| s.bone.as_ref());
                    let joint = bone.and_then(|b| doc.model.bones.iter().position(|x| &x.name == b)).and_then(|i| u16::try_from(i).ok());
                    // A weapon a mechanism drives: a joint per role bone, the pooled casings and the flash.
                    let mech = joint.and(held.mesh.links.key.as_ref()).and_then(|k| crate::held_weapon::mechanism_for(root, k.as_str()));
                    let mut bone_joints = BTreeMap::new();
                    if let (Some(mech), Some(holder)) = (mech.as_ref(), joint) {
                        bone_joints = crate::held_weapon::dress_weapon(snapshot, mech, &held.mesh, &slot.name, &option.name, holder, held.local, &mut extra, &mut faces);
                    }
                    let magazine = mech.as_ref().and_then(|m| m.rig(genos_weapons::Role::Magazine)).map(|r| r.bone.clone());
                    for attached in attachments(&held.mesh, &held.path, root, HOLD_DEPTH - 1, &mut notes) {
                        // An attachment held at a socket on a role bone (the magazine) moves with that role.
                        let bone = held.mesh.links.sockets.iter().find(|s| s.name == attached.slot).and_then(|s| s.bone.clone());
                        let on = bone.as_ref().and_then(|b| bone_joints.get(b)).copied();
                        let file = root.join(&attached.path);
                        append(snapshot, &attached.mesh, &file, held.local.then(attached.local), on.or(joint), &BTreeMap::new(), &mut faces);
                        // The magazine has a spare: the one the hand draws from the pouch while an empty change drops the old one.
                        if let (Some(b), Some(holder), true) = (bone.as_ref(), joint, on.is_some() && bone == magazine) {
                            let spare = crate::held_weapon::add_spare(snapshot, &held.mesh, b, &slot.name, &option.name, holder, held.local, &mut extra);
                            append(snapshot, &attached.mesh, &file, held.local.then(attached.local), Some(spare), &BTreeMap::new(), &mut faces);
                        }
                    }
                    append(snapshot, &held.mesh, &root.join(&held.path), held.local, joint, &bone_joints, &mut faces);
                    drawn += 1;
                }
            }
            let key = part_key(&slot.name, &option.name);
            if let Some(shown) = snapshot.slots.iter_mut().find(|s| s.name == slot.name) {
                if let Some(i) = shown.options.iter().position(|o| *o == option.name) {
                    if let Some(parts) = shown.option_parts.get_mut(i) {
                        parts.push(key.clone());
                    }
                    if let Some(note) = shown.option_notes.get_mut(i) {
                        *note = notes.join("; ");
                    }
                }
            }
            snapshot.part_faces.insert(key, faces);
            problems.extend(notes.into_iter().map(|n| format!("slot {} option {}: {n}", slot.name, option.name)));
        }
    }
    if let Some(name) = editor {
        crate::held_weapon::set_extra(name, extra);
    }
    (drawn, problems)
}

/// Append `mesh` (the document at `file`) placed by `place`, skinned whole
/// to bone `joint` or fixed (a vertex bound most to a bone in `bones`, a
/// held weapon's role bone, takes that joint), with its part colours, and
/// with its own maps and UVs when it has maps and every face has UVs; push
/// its face indices to `faces`.
fn append(snapshot: &mut genos_scene::MeshSnapshot, mesh: &Mesh, file: &Path, place: Frame, joint: Option<u16>, bones: &BTreeMap<String, u16>, faces: &mut Vec<u32>) {
    let mut at = BTreeMap::new();
    for (id, p) in &mesh.model.vertices {
        let moved = place.point(vec3(*p));
        let joint = mesh.model.weights.get(id).and_then(|w| w.iter().max_by(|a, b| a.weight.total_cmp(&b.weight))).and_then(|w| bones.get(&w.bone)).copied().or(joint);
        at.insert(*id, u32::try_from(snapshot.positions.len()).unwrap_or(u32::MAX));
        snapshot.positions.push([moved.x, moved.y, moved.z]);
        snapshot.weights.push(joint.map(|j| (u32::from(j), 1.0)));
        snapshot.skin_influences.push(joint.map_or(([0; 4], [0.0; 4]), |j| ([j, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])));
    }
    let uv = |id: &u64, corners: &[u64]| -> Option<Vec<[f32; 2]>> {
        let mapped = mesh.model.uvs.get(id)?;
        corners.iter().map(|v| mapped.get(v).map(|c| [genos_math::f32_from_f64(c[0]), genos_math::f32_from_f64(c[1])])).collect()
    };
    let maps = crate::mesh_snapshot::maps_beside(file, mesh.texture.as_deref(), crate::mesh_snapshot::HELD_TEXTURE);
    let textured = maps.any() && mesh.model.faces.iter().all(|(id, corners)| corners.len() < 3 || uv(id, corners).is_some());
    snapshot.held_maps.push(if textured { maps } else { genos_scene::SnapshotMaps::default() });
    let set = u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX);
    snapshot.face_maps.resize(snapshot.faces.len(), 0);
    if textured && snapshot.face_uvs.is_empty() {
        snapshot.face_uvs.resize(snapshot.faces.len(), Vec::new());
    }
    let colours = mesh.face_colors();
    for (id, corners) in &mesh.model.faces {
        let face: Vec<u32> = corners.iter().filter_map(|v| at.get(v).copied()).collect();
        if face.len() != corners.len() || face.len() < 3 {
            continue;
        }
        faces.push(u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX));
        snapshot.faces.push(face);
        snapshot.face_maps.push(set);
        if !snapshot.face_colors.is_empty() {
            snapshot.face_colors.push(colours.get(id).map(|c| c.map(genos_math::f32_from_f64)));
        }
        if !snapshot.face_uvs.is_empty() {
            // Without maps the face draws in its part colour.
            snapshot.face_uvs.push(if textured { uv(id, corners).unwrap_or_default() } else { Vec::new() });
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

    /// The mean of the points `faces` (indices into `snapshot.faces`) use.
    fn drawn_centre(snapshot: &genos_scene::MeshSnapshot, faces: &[u32]) -> [f32; 3] {
        let corners: std::collections::BTreeSet<u32> = faces.iter().flat_map(|f| snapshot.faces[usize::try_from(*f).expect("index")].iter().copied()).collect();
        let sum = corners.iter().fold([0.0_f32; 3], |s, c| {
            let p = snapshot.positions[usize::try_from(*c).expect("index")];
            [s[0] + p[0], s[1] + p[1], s[2] + p[2]]
        });
        let n = f32::from(u16::try_from(corners.len()).expect("few points"));
        sum.map(|c| c / n)
    }

    /// Where the mean of document `path`'s points lands when its origin is on `socket`.
    fn on_socket(root: &Path, path: &str, socket: [f64; 3]) -> [f32; 3] {
        let mesh = read(root, path).expect(path);
        let n = f32::from(u16::try_from(mesh.model.vertices.len()).expect("few points"));
        let sum = mesh.model.vertices.values().fold(Vec3::new(0.0, 0.0, 0.0), |s, p| s + vec3(*p));
        let at = vec3(socket) + sum * (1.0 / n);
        [at.x, at.y, at.z]
    }

    #[test]
    fn the_viewer_draws_each_attachment_of_the_test_rifle_at_its_socket_and_notes_a_missing_file() {
        let (name, root) = ("held-viewer-rifle", genos_scene_lib::repo_root());
        let file = root.join("assets/test/meshes/test_rifle.json");
        if std::fs::read_to_string(&file).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
        ask("mesh_doc_open", &format!(r#"{{"name":"{name}","native":{{}}}}"#)).expect("open");
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{{"command":"load","path":"{}"}}}}"#, file.display())).expect("load");
        let rifle = read(&root, "assets/test/meshes/test_rifle.json").expect("rifle");
        let socket = |slot: &str| rifle.links.sockets.iter().find(|s| s.name == slot).expect(slot).position;
        let snapshot = view_snapshot(name).expect("snapshot");
        let mut sets = std::collections::BTreeSet::new();
        for slot in ["optic", "muzzle", "foregrip", "rail_side", "magazine"] {
            let shown = snapshot.slots.iter().find(|s| s.name == slot).expect(slot);
            let option = shown.active.clone().expect("a default option");
            assert_eq!(shown.parts_of(&option), [format!("{slot}/{option}")], "the option's faces are its part, so the drawer switches them");
            let faces = snapshot.part_faces.get(&format!("{slot}/{option}")).expect("its faces");
            assert!(!faces.is_empty(), "{slot}: the attachment is drawn");
            let want = on_socket(&root, &format!("assets/test/meshes/test_rifle/test_{slot}.json"), socket(slot));
            assert!(gap(drawn_centre(&snapshot, faces), want) < 1e-4, "{slot}: its origin is on the rifle's {slot} socket");
            let set: std::collections::BTreeSet<u16> = faces.iter().map(|f| snapshot.map_set_of(usize::try_from(*f).expect("index"))).collect();
            assert!(set.len() == 1 && !set.contains(&0), "{slot}: its faces read its own maps, not the rifle's: {set:?}");
            sets.extend(set);
            assert_eq!(shown.note_of(&option), "");
        }
        assert_eq!(sets.len(), 5, "one map set per attachment");
        let muzzle = r#"{"command":"set_slot","name":"muzzle","order":2,"optional":false,"default":"test_muzzle","options":[
            {"name":"test_muzzle","mesh":{"path":"assets/test/meshes/test_rifle/test_muzzle.json"}},
            {"name":"long","mesh":{"path":"assets/test/meshes/test_rifle/test_rail_side.json"}},
            {"name":"gone","mesh":{"path":"assets/test/meshes/test_rifle/missing.json"}}]}"#;
        ask("mesh_doc_command", &format!(r#"{{"name":"{name}","command":{muzzle}}}"#)).expect("set_slot");
        let snapshot = view_snapshot(name).expect("snapshot");
        let shown = snapshot.slots.iter().find(|s| s.name == "muzzle").expect("muzzle");
        let long = snapshot.part_faces.get("muzzle/long").expect("the other option is drawn too, to switch to");
        let want = on_socket(&root, "assets/test/meshes/test_rifle/test_rail_side.json", socket("muzzle"));
        assert!(gap(drawn_centre(&snapshot, long), want) < 1e-4, "an option is held by its slot's socket");
        assert!(shown.note_of("gone").contains("missing.json does not load"), "{:?}", shown.note_of("gone"));
        assert!(snapshot.part_faces.get("muzzle/gone").is_some_and(Vec::is_empty));
        let held = snapshot.checks.iter().find(|c| c.name == "held").expect("a held check");
        assert!(!held.ok && held.detail.contains("missing.json"), "{}", held.detail);
        let _ = ask("mesh_doc_close", &format!(r#"{{"name":"{name}"}}"#));
    }

    #[test]
    fn an_attachments_own_mesh_slot_is_held_at_its_socket_and_a_loop_stops_at_the_depth() {
        let root = genos_scene_lib::repo_root();
        let text = std::fs::read_to_string(root.join("assets/test/meshes/test_rifle.json")).expect("the test rifle");
        if text.starts_with("version https://git-lfs") {
            return;
        }
        // A project where the rifle's optic slot shows the rifle itself: the
        // optic holds a rifle, whose optic holds a rifle, and so on.
        let project = std::env::temp_dir().join(format!("genos-held-loop-{}", std::process::id()));
        let kit = "assets/test/meshes/test_rifle";
        std::fs::create_dir_all(project.join(kit)).expect("project");
        for slot in ["muzzle", "foregrip", "rail_side", "magazine"] {
            std::fs::copy(root.join(format!("{kit}/test_{slot}.json")), project.join(format!("{kit}/test_{slot}.json"))).expect("copy");
        }
        let mut looped = Mesh::load_text(&text).expect("rifle");
        looped.slots.get_mut("optic").expect("optic").options[0].target = Target::Mesh(genos_assets::AssetRef::path("loop.json"));
        std::fs::write(project.join("loop.json"), looped.save_text()).expect("write");
        let mut problems = Vec::new();
        let found = attachments(&looped, "loop.json", &project, HOLD_DEPTH, &mut problems);
        let _ = std::fs::remove_dir_all(&project);
        // Each level holds four attachments and one rifle; the last rifle's own are not read.
        assert_eq!(found.len(), 5 * HOLD_DEPTH, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("more than 4 levels")), "{problems:?}");
        // The rifle in the optic slot has its grip on the optic socket; its
        // muzzle attachment sits on its own muzzle socket.
        let socket = |slot: &str| vec3(looped.links.sockets.iter().find(|s| s.name == slot).expect(slot).position);
        let want = socket("optic") - socket(GRIP_SOCKET) + socket("muzzle");
        let muzzles: Vec<Vec3> = found.iter().filter(|a| a.slot == "muzzle").map(|a| a.local.point(Vec3::new(0.0, 0.0, 0.0))).collect();
        assert!(muzzles.iter().any(|p| (*p - want).length() < 1e-5), "{muzzles:?} has no {want:?}");
    }
}
