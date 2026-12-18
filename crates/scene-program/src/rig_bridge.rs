//! The mesh document's rig and clips in the engine's pose runtime (animation
//! plan, stage 0).
//!
//! A mesh document's bone is a rest head with no rest rotation, and a clip key
//! turns it about that head by Euler degrees (Z·Y·X, in its parent's frame).
//! That is a joint hierarchy whose rest translation is the head minus the
//! parent's head and whose rest rotation is identity; a key is a local
//! quaternion. [`Rig::from_mesh`] builds that [`Skeleton`], reordered so each
//! parent comes first, and [`Rig::clip`] turns a document clip into a pose
//! runtime [`Clip`]. Everything after sampling (layers, masks, aim offsets,
//! IK) works on the runtime's local poses; [`Rig::palette`] turns a pose back
//! into the dual quaternions and bone heads the viewer's GPU skinning reads,
//! in the document's bone order. The mesh kernel's own sampler is the oracle:
//! `tests` check the two agree.

use std::collections::BTreeMap;

use genos_load::{Channel, ChannelPath, Clip, Interpolation};
use genos_meshkernel::Mesh;
use genos_scene::{JointIndex, JointTransform, Mat4, Skeleton, SkeletonJoint};

/// A quaternion as `[w, x, y, z]`, in f64 for the palette.
type Q = [f64; 4];

fn q_mul(a: Q, b: Q) -> Q {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

fn q_rotate(q: Q, v: [f64; 3]) -> [f64; 3] {
    let p = q_mul(q_mul(q, [0.0, v[0], v[1], v[2]]), [q[0], -q[1], -q[2], -q[3]]);
    [p[1], p[2], p[3]]
}

/// The rotation `Rz · Ry · Rx` of Euler degrees, as the mesh kernel builds it.
#[must_use]
pub fn euler_quat(degrees: [f64; 3]) -> Q {
    let half = |d: f64| (d.to_radians() * 0.5).sin_cos();
    let (sx, cx) = half(degrees[0]);
    let (sy, cy) = half(degrees[1]);
    let (sz, cz) = half(degrees[2]);
    q_mul(q_mul([cz, 0.0, 0.0, sz], [cy, 0.0, sy, 0.0]), [cx, sx, 0.0, 0.0])
}

/// The animator's joint limits for `joints` (slot order) from the shared skeleton's ranges and share rules.
#[must_use]
pub fn limits_of(skeleton: &genos_assets::anim::Skeleton, joints: &[String]) -> genos_scene::limits::Limits {
    genos_scene::limits::Limits::bind(joints, |name| Some((skeleton.bone(name)?.limit?, skeleton.axes(name)?)), &skeleton.shares)
}

fn narrow(value: f64) -> f32 {
    genos_math::f32_from_f64(value)
}

/// A mesh document's rig in the pose runtime.
#[derive(Clone, Debug)]
pub struct Rig {
    pub skeleton: Skeleton,
    /// Runtime slot to the document's bone index.
    pub document_index: Vec<usize>,
    /// Bone name to runtime slot.
    pub slot: BTreeMap<String, usize>,
    /// Rest head of each runtime slot, in the document's frame.
    heads: Vec<[f64; 3]>,
    /// Rest tail of each runtime slot, when the bone has one.
    tails: Vec<Option<[f64; 3]>>,
    /// Parent slot of each runtime slot.
    parents: Vec<Option<usize>>,
}

/// One posed bone: its head, and the dual quaternion `(real, dual)` as the
/// viewer's GLSL reads it, `[x, y, z, w]` each.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// In the document's bone order.
    pub dual_quats: Vec<[[f32; 4]; 2]>,
    /// In the document's bone order.
    pub heads: Vec<[f64; 3]>,
    /// Posed tails, in the document's bone order.
    pub tails: Vec<Option<[f64; 3]>>,
}

impl Rig {
    /// A garment can omit trailing attachment joints. Both the local pose
    /// and the document-order skin palette must share the same prefix.
    pub(crate) fn covers(&self, garment: &Self) -> bool {
        self.document_index.starts_with(&garment.document_index)
            && self.heads.starts_with(&garment.heads)
            && self.skeleton.joints().starts_with(garment.skeleton.joints())
    }

    /// The rig of `mesh`'s bones.
    ///
    /// # Errors
    /// A bone names a parent that does not exist, the parents form a cycle,
    /// or there are more bones than the runtime can index.
    pub fn from_mesh(mesh: &Mesh) -> Result<Rig, String> {
        let bones = &mesh.model.bones;
        let index_of: BTreeMap<&str, usize> = bones.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
        let mut order: Vec<usize> = Vec::with_capacity(bones.len());
        let mut placed = vec![false; bones.len()];
        while order.len() < bones.len() {
            let before = order.len();
            for (i, bone) in bones.iter().enumerate() {
                if placed[i] {
                    continue;
                }
                let ready = match bone.parent.as_deref() {
                    None => true,
                    Some(parent) => match index_of.get(parent) {
                        Some(&p) => placed[p],
                        None => return Err(format!("bone {} names parent {parent}, which is not a bone", bone.name)),
                    },
                };
                if ready {
                    placed[i] = true;
                    order.push(i);
                }
            }
            if order.len() == before {
                return Err("the bone parents form a cycle".into());
            }
        }
        let slot: BTreeMap<String, usize> = order.iter().enumerate().map(|(s, &i)| (bones[i].name.clone(), s)).collect();
        let mut joints = Vec::with_capacity(order.len());
        let mut heads = Vec::with_capacity(order.len());
        let mut tails = Vec::with_capacity(order.len());
        let mut parents = Vec::with_capacity(order.len());
        for &i in &order {
            let bone = &bones[i];
            let parent_slot = bone.parent.as_deref().and_then(|p| slot.get(p).copied());
            let parent_head = parent_slot.map_or([0.0; 3], |p: usize| heads[p]);
            let local = [bone.position[0] - parent_head[0], bone.position[1] - parent_head[1], bone.position[2] - parent_head[2]];
            let parent = parent_slot.map(|p| u16::try_from(p).map(JointIndex::new)).transpose().map_err(|_| "too many bones for the pose runtime".to_owned())?;
            joints.push(SkeletonJoint {
                name: bone.name.clone(),
                parent,
                inverse_bind: Mat4::from_translation(genos_scene::Vec3::new(narrow(-bone.position[0]), narrow(-bone.position[1]), narrow(-bone.position[2]))),
                rest: JointTransform::from_parts(local.map(narrow), [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
                ancestor: Mat4::IDENTITY,
            });
            heads.push(bone.position);
            tails.push(bone.tail);
            parents.push(parent_slot);
        }
        let skeleton = Skeleton::try_from_joints(joints).map_err(|err| err.to_string())?;
        Ok(Rig { skeleton, document_index: order, slot, heads, tails, parents })
    }

    /// The document clip `name` as a pose runtime clip: one linear rotation
    /// channel per track. The mesh kernel interpolates Euler angles and the
    /// runtime slerps quaternions; they agree at the keys and differ between
    /// them on a large swing (6 mm on the humanoid `death` clip). So each track is
    /// sampled through the kernel's own interpolation at the 60 Hz sim rate and
    /// at every authored key, and the runtime slerps between those samples.
    ///
    /// # Errors
    /// The document has no clip of that name, or a track names a bone the rig lacks.
    pub fn clip(&self, mesh: &Mesh, name: &str) -> Result<Clip, String> {
        let clip = mesh.clips().into_iter().find(|c| c.name == name).ok_or_else(|| format!("there is no clip {name:?}"))?;
        self.clip_of(clip)
    }

    /// A clip in the mesh document's form (its own, or one of a clip set) as a
    /// pose runtime clip; see [`Rig::clip`].
    ///
    /// # Errors
    /// A track names a bone the rig lacks.
    pub fn clip_of(&self, clip: &genos_meshkernel::clip::Clip) -> Result<Clip, String> {
        let name = &clip.name;
        let mut channels = Vec::with_capacity(clip.tracks.len());
        for track in &clip.tracks {
            let joint = *self.slot.get(&track.bone).ok_or_else(|| format!("clip {name}: bone {} is not on the rig", track.bone))?;
            let mut times: Vec<f64> = track.keys.iter().map(|k| k.time).collect();
            let last = track.keys.last().map_or(0.0, |k| k.time);
            let steps = (last * f64::from(genos_scene::SIM_HZ)).ceil();
            let mut step = 0.0;
            while step <= steps {
                times.push((step / f64::from(genos_scene::SIM_HZ)).min(last));
                step += 1.0;
            }
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            let mut values = Vec::with_capacity(times.len() * 4);
            let mut previous: Option<Q> = None;
            for &time in &times {
                let mut q = euler_quat(genos_meshkernel::clip::rotation_at(&track.keys, time));
                // Keep each key on the same hemisphere as the one before, so slerp takes the short way.
                if previous.is_some_and(|p| p[0] * q[0] + p[1] * q[1] + p[2] * q[2] + p[3] * q[3] < 0.0) {
                    q = q.map(|c| -c);
                }
                previous = Some(q);
                values.extend([narrow(q[1]), narrow(q[2]), narrow(q[3]), narrow(q[0])]);
            }
            let index = u16::try_from(joint).map_err(|_| "too many bones for the pose runtime".to_owned())?;
            if track.moves() {
                // A key's offset moves the head in the parent's frame: the
                // joint's rest translation plus the offset.
                let parent_head = self.parents[joint].map_or([0.0; 3], |p| self.heads[p]);
                let mut moved = Vec::with_capacity(times.len() * 3);
                for &time in &times {
                    let offset = genos_meshkernel::clip::offset_at(&track.keys, time);
                    moved.extend((0..3).map(|k| narrow(self.heads[joint][k] - parent_head[k] + offset[k])));
                }
                channels.push(Channel { joint: index, path: ChannelPath::Translation, interpolation: Interpolation::Linear, times: times.iter().map(|t| narrow(*t)).collect(), values: moved });
            }
            channels.push(Channel {
                joint: index,
                path: ChannelPath::Rotation,
                interpolation: Interpolation::Linear,
                times: times.iter().map(|t| narrow(*t)).collect(),
                values,
            });
        }
        Ok(Clip { name: clip.name.clone(), duration: narrow(clip.duration), skin: 0, animation: 0, channels })
    }

    /// The palette of a runtime pose: world rotation and head per bone, then
    /// the skinning dual quaternion (the rest head moved to its posed place).
    ///
    /// # Errors
    /// The pose length is not the rig's.
    pub fn palette(&self, pose: &[JointTransform]) -> Result<Palette, String> {
        if pose.len() != self.heads.len() {
            return Err(format!("a pose of {} joints for a rig of {}", pose.len(), self.heads.len()));
        }
        let mut world_q: Vec<Q> = Vec::with_capacity(pose.len());
        let mut world_t: Vec<[f64; 3]> = Vec::with_capacity(pose.len());
        for (s, local) in pose.iter().enumerate() {
            let r = local.rotation;
            let lq: Q = [f64::from(r.w), f64::from(r.x), f64::from(r.y), f64::from(r.z)];
            let lt = [f64::from(local.translation.x), f64::from(local.translation.y), f64::from(local.translation.z)];
            let (q, t) = match self.parents[s] {
                None => (lq, lt),
                Some(p) => {
                    let moved = q_rotate(world_q[p], lt);
                    (q_mul(world_q[p], lq), [world_t[p][0] + moved[0], world_t[p][1] + moved[1], world_t[p][2] + moved[2]])
                }
            };
            world_q.push(q);
            world_t.push(t);
        }
        let mut dual_quats = vec![[[0.0_f32, 0.0, 0.0, 1.0], [0.0; 4]]; pose.len()];
        let mut heads = vec![[0.0; 3]; pose.len()];
        let mut tails = vec![None; pose.len()];
        for s in 0..pose.len() {
            let q = world_q[s];
            let rest = q_rotate(q, self.heads[s]);
            let t = [world_t[s][0] - rest[0], world_t[s][1] - rest[1], world_t[s][2] - rest[2]];
            let d = q_mul([0.0, t[0], t[1], t[2]], q).map(|c| 0.5 * c);
            let at = self.document_index[s];
            dual_quats[at] = [[narrow(q[1]), narrow(q[2]), narrow(q[3]), narrow(q[0])], [narrow(d[1]), narrow(d[2]), narrow(d[3]), narrow(d[0])]];
            heads[at] = world_t[s];
            tails[at] = self.tails[s].map(|tail| {
                let r = q_rotate(q, tail);
                [r[0] + t[0], r[1] + t[1], r[2] + t[2]]
            });
        }
        Ok(Palette { dual_quats, heads, tails })
    }

    /// The rest pose.
    #[must_use]
    pub fn rest(&self) -> Vec<JointTransform> {
        let mut pose = vec![JointTransform::IDENTITY; self.heads.len()];
        let _ = genos_scene::write_rest(&self.skeleton, &mut pose);
        pose
    }

    /// Sample `clip` at `time` seconds (held in its duration) into a runtime pose.
    ///
    /// # Errors
    /// The sample is refused (a non-finite time).
    pub fn sample(&self, clip: &Clip, time: f32) -> Result<Vec<JointTransform>, String> {
        let mut pose = self.rest();
        let mut trs = vec![[0.0_f32; 10]; pose.len()];
        if genos_scene::sample_pose(&self.skeleton, clip, time, &mut trs, &mut pose) {
            Ok(pose)
        } else {
            Err(format!("clip {} refused time {time}", clip.name))
        }
    }
}

/// A clip in the mesh document's form from its JSON: `{name, duration,
/// tracks: [{bone, keys: [{time, rotation}]}]}`, as a `.clips` clip set and a
/// mesh document both write it.
///
/// # Errors
/// A field is missing or not a number.
pub fn kernel_clip(value: &genos_mcp::json::Value) -> Result<genos_meshkernel::clip::Clip, String> {
    use genos_mcp::json::Value;
    use genos_meshkernel::clip::{Clip as KernelClip, Key, Track};
    let name = value.get("name").and_then(Value::as_str).ok_or("a clip needs a name")?.to_owned();
    let duration = value.get("duration").and_then(Value::as_f64).ok_or_else(|| format!("clip {name} needs duration"))?;
    let mut tracks = Vec::new();
    for track in value.get("tracks").and_then(Value::as_array).ok_or_else(|| format!("clip {name} needs tracks"))? {
        let bone = track.get("bone").and_then(Value::as_str).ok_or_else(|| format!("clip {name}: a track needs a bone"))?.to_owned();
        let mut keys = Vec::new();
        for key in track.get("keys").and_then(Value::as_array).ok_or_else(|| format!("clip {name}: track {bone} needs keys"))? {
            let time = key.get("time").and_then(Value::as_f64).ok_or_else(|| format!("clip {name}: a key needs a time"))?;
            let r = key.get("rotation").and_then(Value::as_array).filter(|r| r.len() == 3).ok_or_else(|| format!("clip {name}: a key needs rotation [x, y, z] degrees"))?;
            let at = |i: usize| r[i].as_f64().ok_or_else(|| format!("clip {name}: a rotation is three numbers"));
            keys.push(Key { time, rotation: [at(0)?, at(1)?, at(2)?], offset: genos_meshkernel::clip::offset_of(key)? });
        }
        tracks.push(Track { bone, keys });
    }
    Ok(KernelClip { name, duration, tracks })
}

/// The clips of the clip sets `mesh` opts in to, and of each slot's active
/// option, read from `root`: clip set path and clip, in resolution order. A
/// clip set that cannot be read is skipped with its reason.
#[must_use]
pub fn shared_clips(mesh: &Mesh, root: &std::path::Path) -> (Vec<(String, genos_meshkernel::clip::Clip)>, Vec<String>) {
    shared_clips_worn(mesh, root, &BTreeMap::new())
}

/// The clip sets `mesh` plays from: each slot's option (the one in `worn`,
/// else the active one), the outermost slot first (by order, then name),
/// then its own. The first clip of a name wins, so a worn weapon's set
/// replaces the character's clips of the same name (the pistol's `carry`
/// and `aim_c` over the rifle's), and a plate carrier's aim (the butt on its
/// face) the coat's and the body's, as with the sockets
/// (`genos_meshkernel::layers::resolved_sockets`). An
/// option that shows another mesh (a held weapon) puts that mesh's own slots'
/// active options' sets (its fitted foregrip's `support_l`) before its own.
fn clip_set_paths(mesh: &Mesh, root: &std::path::Path, worn: &BTreeMap<String, String>) -> Vec<String> {
    let mut sets: Vec<String> = Vec::new();
    let mut slots: Vec<_> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (b.order, &b.name).cmp(&(a.order, &a.name)));
    for slot in slots {
        // `none` takes an optional slot's option off.
        let chosen = worn.get(&slot.name).filter(|o| slot.option(o).is_some() || o.as_str() == "none").map(String::as_str);
        if let Some(option) = chosen.or(slot.active.as_deref()).and_then(|a| slot.option(a)) {
            if let genos_meshkernel::layers::Target::Mesh(reference) = &option.target {
                if let Ok(held) = std::fs::read_to_string(root.join(&reference.path)).map_err(|e| e.to_string()).and_then(|t| Mesh::load_text(&t)) {
                    sets.extend(attachment_sets(&held));
                }
            }
            sets.extend(option.clip_sets.iter().map(|r| r.path.clone()));
        }
    }
    sets.extend(mesh.links.clip_sets.iter().map(|r| r.path.clone()));
    sets
}

/// The clip sets of the active option of each of `held`'s slots, slots by order then name.
fn attachment_sets(held: &Mesh) -> Vec<String> {
    let mut slots: Vec<_> = held.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    slots.iter().filter_map(|slot| slot.active.as_deref().and_then(|a| slot.option(a))).flat_map(|o| o.clip_sets.iter().map(|r| r.path.clone())).collect()
}

/// A clip's named curve: the clip's name, the curve's name, and `(time, value)` keys.
pub type NamedCurve = (String, String, Vec<(f32, f32)>);

/// The named curves of the clips in `mesh`'s clip sets (`foot_l_plant`):
/// clip name, curve name and `(time, value)` keys. A clip's `curves` is an
/// object of curve name to `[[time, value], ...]`, time rising.
#[must_use]
pub fn clip_curves(mesh: &Mesh, root: &std::path::Path, worn: &BTreeMap<String, String>) -> Vec<NamedCurve> {
    use genos_mcp::json::Value;
    let mut out = Vec::new();
    for path in clip_set_paths(mesh, root, worn) {
        let Ok(doc) = std::fs::read_to_string(root.join(&path)).map_err(|e| e.to_string()).and_then(|t| genos_mcp::json::parse(&t)) else { continue };
        for clip in doc.get("clips").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let (Some(name), Some(Value::Object(curves))) = (clip.get("name").and_then(Value::as_str), clip.get("curves")) else { continue };
            for (curve, keys) in curves {
                let keys: Vec<(f32, f32)> = keys.as_array().map_or(&[][..], |l| l).iter().filter_map(|k| { let pair = k.as_array().filter(|p| p.len() == 2)?; Some((narrow(pair[0].as_f64()?), narrow(pair[1].as_f64()?))) }).collect();
                out.push((name.to_owned(), curve.clone(), keys));
            }
        }
    }
    out
}

/// The `action` objects of the human action clips in `mesh`'s clip sets
/// (`rack_handle`, `mag_change_empty`, ...), by clip name; the first clip of
/// a name wins, as with the clips. A clip whose `action` does not read is
/// left out.
#[must_use]
pub fn clip_actions(mesh: &Mesh, root: &std::path::Path, worn: &BTreeMap<String, String>) -> BTreeMap<String, genos_weapons::hands::HandClip> {
    use genos_mcp::json::Value;
    let mut out = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for path in clip_set_paths(mesh, root, worn) {
        let Ok(doc) = std::fs::read_to_string(root.join(&path)).map_err(|e| e.to_string()).and_then(|t| genos_mcp::json::parse(&t)) else { continue };
        for clip in doc.get("clips").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let Some(name) = clip.get("name").and_then(Value::as_str) else { continue };
            if !seen.insert(name.to_owned()) {
                continue;
            }
            let (Some(action), Some(duration)) = (clip.get("action"), clip.get("duration").and_then(Value::as_f64)) else { continue };
            if let Ok(hand) = genos_weapons::hands::HandClip::from_json(name, duration, action) {
                out.insert(name.to_owned(), hand);
            }
        }
    }
    out
}

/// As [`shared_clips`], with `worn` (slot to option) in place of the
/// document's active option where it names one: the viewer's choice.
#[must_use]
pub fn shared_clips_worn(mesh: &Mesh, root: &std::path::Path, worn: &BTreeMap<String, String>) -> (Vec<(String, genos_meshkernel::clip::Clip)>, Vec<String>) {
    let sets = clip_set_paths(mesh, root, worn);
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for path in sets {
        let read = std::fs::read_to_string(root.join(&path)).map_err(|e| e.to_string()).and_then(|t| genos_mcp::json::parse(&t));
        match read {
            Ok(doc) => {
                for clip in doc.get("clips").and_then(genos_mcp::json::Value::as_array).map_or(&[][..], |l| l) {
                    match kernel_clip(clip) {
                        Ok(c) => out.push((path.clone(), c)),
                        Err(e) => problems.push(format!("{path}: {e}")),
                    }
                }
            }
            Err(e) => problems.push(format!("{path}: {e}")),
        }
    }
    (out, problems)
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
mod tests {
    use super::*;

    #[test]
    fn a_held_weapons_fitted_attachment_brings_its_clip_sets_before_the_weapons() {
        let Some(mut mesh) = mannequin() else { return };
        let slot = mesh.slots.get_mut("weapon").expect("a weapon slot");
        let option = slot.options.iter_mut().find(|o| o.name == "test_rifle").expect("the rifle option");
        option.target = genos_meshkernel::layers::Target::Mesh(genos_assets::AssetRef { path: "assets/meshes/m4_rifle.json".to_owned(), key: None });
        let root = genos_scene_lib::repo_root();
        if std::fs::read_to_string(root.join("assets/meshes/m4_rifle.json")).map_or(true, |t| t.starts_with("version https://git-lfs")) {
            return;
        }
        let sets = clip_set_paths(&mesh, &root, &BTreeMap::new());
        let fitted = sets.iter().position(|p| p == "assets/anims/humanoid_m4_vertical.clips").expect("the vertical foregrip's set");
        let own = sets.iter().position(|p| p == "assets/test/anims/test_humanoid_rifle.clips").expect("the option's own set");
        assert!(fitted < own, "the fitted foregrip's support_l wins: {sets:?}");
    }

    fn mannequin() -> Option<Mesh> {
        let path = genos_scene_lib::repo_root().join("assets/test/meshes/test_mannequin.json");
        let text = std::fs::read_to_string(path).ok()?;
        if text.starts_with("version https://git-lfs") {
            return None;
        }
        let mut mesh = Mesh::load_text(&text).ok()?;
        // The mannequin's clips live in its clip sets; the oracle samples clips it holds, so copy them in.
        let (shared, problems) = shared_clips(&mesh, &genos_scene_lib::repo_root());
        assert!(problems.is_empty(), "{problems:?}");
        for (_, clip) in shared {
            mesh.set_clip(&clip.name, clip.duration, clip.tracks).expect("a shared clip fits the mannequin's rig");
        }
        Some(mesh)
    }

    fn worst(rig: &Rig, mesh: &Mesh, clip: &str, time: f64) -> f64 {
        let runtime = rig.clip(mesh, clip).unwrap_or_else(|_| Clip { name: String::new(), duration: 0.0, skin: 0, animation: 0, channels: Vec::new() });
        let pose = rig.sample(&runtime, narrow(time)).unwrap_or_default();
        let ours = rig.palette(&pose).map(|p| p.heads).unwrap_or_default();
        let oracle = mesh.sample_clip_palette(clip, time, false).map(|p| p.bones).unwrap_or_default();
        mesh.model
            .bones
            .iter()
            .enumerate()
            .map(|(i, bone)| {
                let want = oracle.get(&bone.name).map_or(bone.position, |b| b.position);
                let got = ours.get(i).copied().unwrap_or([f64::NAN; 3]);
                ((got[0] - want[0]).powi(2) + (got[1] - want[1]).powi(2) + (got[2] - want[2]).powi(2)).sqrt()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn the_euler_order_is_the_mesh_kernels() {
        // Rz(90) · Rx(90) takes +Y to +Z, then +Z stays +Z: a point on +Y ends on +Z.
        let q = euler_quat([90.0, 0.0, 90.0]);
        let p = q_rotate(q, [0.0, 1.0, 0.0]);
        assert!((p[0]).abs() < 1e-12 && (p[1]).abs() < 1e-12 && (p[2] - 1.0).abs() < 1e-12, "{p:?}");
    }

    #[test]
    fn every_mannequin_clip_matches_the_mesh_kernel_at_every_key() {
        let Some(mesh) = mannequin() else {
            return; // A clone without the LFS bytes has no mannequin to check.
        };
        let rig = Rig::from_mesh(&mesh).expect("rig");
        assert_eq!(rig.slot.len(), mesh.model.bones.len());
        let rest = rig.palette(&rig.rest()).expect("rest palette");
        for (i, bone) in mesh.model.bones.iter().enumerate() {
            let head = rest.heads[i];
            assert!((head[0] - bone.position[0]).abs() < 1e-6 && (head[1] - bone.position[1]).abs() < 1e-6 && (head[2] - bone.position[2]).abs() < 1e-6, "{}: rest head {head:?}", bone.name);
        }
        let mut checked = 0;
        for clip in mesh.clips() {
            let mut times: Vec<f64> = clip.tracks.iter().flat_map(|t| t.keys.iter().map(|k| k.time)).collect();
            times.sort_by(f64::total_cmp);
            times.dedup();
            for &time in &times {
                let gap = worst(&rig, &mesh, &clip.name, time);
                assert!(gap < 1e-5, "{}@{time}: a bone head is {gap} m from the mesh kernel's", clip.name);
                checked += 1;
            }
            for pair in times.windows(2) {
                let mid = f64::midpoint(pair[0], pair[1]);
                let gap = worst(&rig, &mesh, &clip.name, mid);
                assert!(gap < 5e-4, "{}@{mid}: between keys a bone head is {gap} m from the mesh kernel's", clip.name);
            }
        }
        assert!(checked > 50, "the mannequin's clips have keys to check: {checked}");
    }

    #[test]
    fn a_moved_pelvis_matches_the_mesh_kernel_at_and_between_keys() {
        let Some(mut mesh) = mannequin() else {
            return;
        };
        let key = |time: f64, rotation: [f64; 3], offset: [f64; 3]| genos_meshkernel::clip::Key { time, rotation, offset };
        let tracks = vec![
            genos_meshkernel::clip::Track { bone: "root".into(), keys: vec![key(0.0, [0.0, 0.0, 0.0], [0.0; 3]), key(1.0, [0.0, 30.0, 0.0], [0.0; 3])] },
            genos_meshkernel::clip::Track { bone: "pelvis".into(), keys: vec![key(0.0, [0.0; 3], [0.0; 3]), key(0.5, [5.0, -10.0, 4.0], [0.02, -0.05, 0.1]), key(1.0, [0.0; 3], [0.0; 3])] },
            genos_meshkernel::clip::Track { bone: "thigh_l".into(), keys: vec![key(0.0, [-30.0, 0.0, 0.0], [0.0; 3]), key(1.0, [20.0, 0.0, 0.0], [0.0; 3])] },
        ];
        mesh.set_clip("bob", 1.0, tracks).expect("clip");
        let rig = Rig::from_mesh(&mesh).expect("rig");
        for time in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let gap = worst(&rig, &mesh, "bob", time);
            assert!(gap < 1e-4, "bob@{time}: a bone head is {gap} m from the mesh kernel's");
        }
    }

    #[test]
    fn the_palette_skins_like_the_mesh_kernel() {
        let Some(mesh) = mannequin() else {
            return;
        };
        let rig = Rig::from_mesh(&mesh).expect("rig");
        let clip = rig.clip(&mesh, "walk").expect("walk");
        let ours = rig.palette(&rig.sample(&clip, 0.5).expect("sample")).expect("palette");
        let oracle = mesh.sample_clip_palette("walk", 0.5, false).expect("oracle");
        for (i, (got, want)) in ours.dual_quats.iter().zip(&oracle.dual_quats).enumerate() {
            // q and -q are one rotation; compare on the same hemisphere.
            let sign = if got[0].iter().zip(&want[0]).map(|(a, b)| f64::from(*a) * b).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
            for part in 0..2 {
                for c in 0..4 {
                    let gap = (sign * f64::from(got[part][c]) - want[part][c]).abs();
                    assert!(gap < 1e-4, "bone {} dual quaternion part {part}: {got:?} vs {want:?}", mesh.model.bones[i].name);
                }
            }
        }
    }
}
