//! Joint limits in the editor's mesh viewer: which bones show their range of
//! motion, the draw itself (the lines of [`genos_meshkernel::limit_draw`] in
//! the shown pose), and the edit of a bone's limit in its skeleton file.
//!
//! An agent chooses the bones with `editor_anim_limits` and edits a limit
//! with `editor_anim_limit_edit`. A person does both from the debug menu's
//! Limits tab (`limit_*` knobs). An edit writes the skeleton file and starts
//! the viewer's animators over, so the clamp reads the new ranges.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use genos_assets::anim::{JointLimit, LimitShape, Skeleton};
use genos_debug::Knob;
use genos_math::joint_limit::JointTurn;
use genos_math::{Quat, Vec3};
use genos_mcp::json::{array, bool as flag, float, object, string, Value};
use genos_meshkernel::limit_draw::{self, LimitDraw, PosedJoint};
use genos_scene::SnapshotLimitLine;

use crate::mesh_documents::tools::NATIVE;
use crate::mesh_snapshot::document_root;

/// What the viewer draws limits for.
#[derive(Default)]
struct View {
    /// The document; `None` follows the document the viewer last showed.
    doc: Option<String>,
    /// Bone names, or `all`.
    bones: Vec<String>,
    /// The bone the menu edits.
    edit: Option<String>,
}

static VIEW: Mutex<View> = Mutex::new(View { doc: None, bones: Vec::new(), edit: None });
/// The document the viewer last asked a snapshot or a pose of.
static LAST_DOC: Mutex<Option<String>> = Mutex::new(None);
/// Counts changes to the choice and to the skeleton files: the viewer reads the snapshot again.
static EPOCH: AtomicU64 = AtomicU64::new(0);
/// The skeleton last read: its path, the epoch it was read at, and it.
static SKELETON: Mutex<Option<(PathBuf, u64, Skeleton)>> = Mutex::new(None);
/// Each drawn bone's turn and excess in the last drawn pose.
static DRAWN: Mutex<BTreeMap<String, (JointTurn, f32)>> = Mutex::new(BTreeMap::new());

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Added to a document's revision so the viewer reads it again after a change here.
#[must_use]
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

fn bump() {
    EPOCH.fetch_add(1, Ordering::Relaxed);
}

fn target() -> Option<String> {
    lock(&VIEW).doc.clone().or_else(|| lock(&LAST_DOC).clone())
}

/// The viewer shows document `name` now.
pub fn note_doc(name: &str) {
    let mut last = lock(&LAST_DOC);
    if last.as_deref() != Some(name) {
        *last = Some(name.to_owned());
    }
}

/// Lines are drawn for `name`: it is the target and some bones are chosen.
#[must_use]
pub fn wanted(name: &str) -> bool {
    note_doc(name);
    target().as_deref() == Some(name) && !lock(&VIEW).bones.is_empty()
}

fn skeleton_at(file: &Path) -> Result<Skeleton, String> {
    let now = epoch();
    let mut cache = lock(&SKELETON);
    if let Some((p, at, skeleton)) = cache.as_ref() {
        if p == file && *at == now {
            return Ok(skeleton.clone());
        }
    }
    let path = file.display();
    let text = std::fs::read_to_string(file).map_err(|e| format!("{path}: {e}"))?;
    let skeleton = Skeleton::from_json(&genos_mcp::json::parse(&text)?).map_err(|e| format!("{path}: {e}"))?;
    *cache = Some((file.to_owned(), now, skeleton.clone()));
    Ok(skeleton)
}

fn skeleton_path(mesh: &genos_meshkernel::Mesh) -> Result<String, String> {
    mesh.links.skeleton.as_ref().map(|s| s.path.clone()).ok_or_else(|| "the document links no skeleton (set_skeleton)".to_owned())
}

fn colour(byte: u8) -> f32 {
    f32::from(byte) / 255.0
}

/// The limit lines of document `name` (`mesh`) in the pose `joints`, for the
/// chosen bones; empty when `name` is not the target or the skeleton does not read.
#[must_use]
pub fn lines_for(name: &str, mesh: &genos_meshkernel::Mesh, joints: &[PosedJoint]) -> Vec<SnapshotLimitLine> {
    if !wanted(name) {
        return Vec::new();
    }
    let Ok(skeleton) = skeleton_path(mesh).and_then(|p| skeleton_at(&document_root(name).join(p))) else { return Vec::new() };
    let asked = lock(&VIEW).bones.clone();
    let Ok(chosen) = limit_draw::chosen(&skeleton, &asked) else { return Vec::new() };
    let draws = limit_draw::draws(&skeleton, joints, &chosen);
    let mut last = lock(&DRAWN);
    last.clear();
    last.extend(draws.iter().map(|d| (d.bone.clone(), (d.turn, d.excess))));
    to_lines(&draws)
}

fn to_lines(draws: &[LimitDraw]) -> Vec<SnapshotLimitLine> {
    let point = |v: Vec3| [v.x, v.y, v.z];
    draws
        .iter()
        .flat_map(|d| {
            d.lines.iter().map(move |(a, b, part)| SnapshotLimitLine { a: point(*a), b: point(*b), colour: part.colour(d.past()).map(colour) })
        })
        .collect()
}

/// The posed bones of `mesh` from a palette: each bone's world rotation is
/// the real part of its dual quaternion (`[x, y, z, w]`), its head `heads[i]`.
#[must_use]
pub fn joints_from_palette(mesh: &genos_meshkernel::Mesh, dual_quats: &[[[f32; 4]; 2]], heads: &[[f64; 3]]) -> Vec<PosedJoint> {
    mesh.model
        .bones
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            let r = dual_quats.get(i).map_or([0.0, 0.0, 0.0, 1.0], |d| d[0]);
            let h = heads.get(i).copied().unwrap_or(bone.position);
            PosedJoint {
                name: bone.name.clone(),
                parent: bone.parent.clone(),
                head: Vec3::new(genos_math::f32_from_f64(h[0]), genos_math::f32_from_f64(h[1]), genos_math::f32_from_f64(h[2])),
                rotation: Quat::new(r[0], r[1], r[2], r[3]).normalize(),
            }
        })
        .collect()
}

fn range_json(r: [f32; 2]) -> Value {
    array(vec![float(f64::from(r[0])), float(f64::from(r[1]))])
}

fn limit_json(limit: &JointLimit) -> Value {
    object([
        ("shape", string(limit.shape.name())),
        ("roll", float(f64::from(limit.roll))),
        ("flex", range_json(limit.flex)),
        ("side", range_json(limit.side)),
        ("twist", range_json(limit.twist)),
    ])
}

fn turn_json(turn: JointTurn) -> Value {
    object([("flex", float(f64::from(turn.flex))), ("side", float(f64::from(turn.side))), ("twist", float(f64::from(turn.twist)))])
}

fn document_skeleton(doc: &str) -> Result<String, String> {
    let native = lock(&NATIVE);
    let store = native.as_ref().filter(|s| s.holds(doc)).ok_or_else(|| format!("{doc} is not an open native mesh document"))?;
    skeleton_path(store.value(doc)?)
}

/// The `editor_anim_limits` reply for `doc`: the chosen bones, each with its
/// limit and its turn and excess in the last drawn pose.
fn view_json(doc: &str, path: &str, skeleton: &Skeleton, clamp: bool) -> Value {
    let view = lock(&VIEW);
    let chosen = limit_draw::chosen(skeleton, &view.bones).unwrap_or_default();
    let drawn = lock(&DRAWN);
    let bones = chosen
        .iter()
        .map(|name| {
            let limit = skeleton.bone(name).and_then(|b| b.limit);
            let now = drawn.get(name);
            object([
                ("bone", string(name.clone())),
                ("limit", limit.as_ref().map_or(Value::Null, limit_json)),
                ("turn", now.map_or(Value::Null, |(t, _)| turn_json(*t))),
                ("excess", now.map_or(Value::Null, |(_, e)| float(f64::from(*e)))),
                ("past", now.map_or(Value::Null, |(_, e)| flag(*e > limit_draw::PAST_DEGREES))),
            ])
        })
        .collect();
    let limited = skeleton.bones.iter().filter(|b| b.limit.is_some()).map(|b| string(b.name.clone())).collect();
    object([
        ("document", string(doc)),
        ("skeleton", string(path)),
        ("bones", array(bones)),
        ("limited", array(limited)),
        ("edit", view.edit.clone().map_or(Value::Null, string)),
        ("clamp", flag(clamp)),
    ])
}

/// `editor_anim_limits`: choose the bones whose limits the viewer draws on
/// `doc` (`bones`: names, `all`, or empty to stop), then reply as [`view_json`].
///
/// # Errors
/// `doc` is not an open native document, its skeleton does not read, or a
/// name is not a bone with a limit.
pub fn choose(doc: &str, bones: Option<Vec<String>>, clamp: bool) -> Result<Value, String> {
    let path = document_skeleton(doc)?;
    let skeleton = skeleton_at(&document_root(doc).join(&path))?;
    if let Some(bones) = bones {
        limit_draw::chosen(&skeleton, &bones)?;
        let mut view = lock(&VIEW);
        view.doc = Some(doc.to_owned());
        view.edit = bones.iter().find(|b| *b != "all").cloned().or_else(|| view.edit.clone());
        view.bones = bones;
        drop(view);
        lock(&DRAWN).clear();
        bump();
    }
    Ok(view_json(doc, &path, &skeleton, clamp))
}

/// A limit edit: each field left `None` keeps the bone's value (or the
/// default of a bone with no limit: a box of plus and minus 30 degrees).
#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub shape: Option<LimitShape>,
    pub roll: Option<f32>,
    pub flex: Option<[f32; 2]>,
    pub side: Option<[f32; 2]>,
    pub twist: Option<[f32; 2]>,
    /// Take the bone's limit away.
    pub remove: bool,
}

/// Write `edit` to `bone`'s limit and return the new limit (`None` when removed).
///
/// # Errors
/// The skeleton does not read or write, the bone is not in it, or the limit
/// fails [`JointLimit::check`].
fn write_limit(path: impl AsRef<Path>, bone: &str, edit: &Edit) -> Result<Option<JointLimit>, String> {
    let file = crate::mesh_snapshot::project_root(None).join(path);
    let path = file.display();
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{path}: {e}"))?;
    let mut skeleton = Skeleton::from_json(&genos_mcp::json::parse(&text)?).map_err(|e| format!("{path}: {e}"))?;
    let entry = skeleton.bones.iter_mut().find(|b| b.name == bone).ok_or_else(|| format!("{bone} is not a bone of {path}"))?;
    let limit = if edit.remove {
        None
    } else {
        let old = entry.limit.unwrap_or(JointLimit { shape: LimitShape::Box, roll: 0.0, flex: [-30.0, 30.0], side: [-30.0, 30.0], twist: [-30.0, 30.0] });
        let new = JointLimit {
            shape: edit.shape.unwrap_or(old.shape),
            roll: edit.roll.unwrap_or(old.roll),
            flex: edit.flex.unwrap_or(old.flex),
            side: edit.side.unwrap_or(old.side),
            twist: edit.twist.unwrap_or(old.twist),
        };
        new.check().map_err(|e| format!("{bone}: {e}"))?;
        Some(new)
    };
    entry.limit = limit;
    let mut out = genos_mcp::json::encode(&skeleton.to_json());
    out.push('\n');
    std::fs::write(&file, out).map_err(|e| format!("{path}: {e}"))?;
    bump();
    crate::mesh_snapshot::restart_animators();
    Ok(limit)
}

/// `editor_anim_limit_edit`: edit `bone`'s limit in the skeleton of `doc`
/// (or in the skeleton file `skeleton`), and reply with the new limit and
/// the bone's excess over it in the last drawn pose.
///
/// # Errors
/// As [`write_limit`], or neither a document nor a skeleton is given.
pub fn edit(doc: Option<&str>, skeleton: Option<&str>, bone: &str, edit: &Edit) -> Result<Value, String> {
    let (path, file) = match (skeleton, doc) {
        (Some(path), _) => (path.to_owned(), PathBuf::from(path)),
        (None, Some(doc)) => {
            let path = document_skeleton(doc)?;
            let file = document_root(doc).join(&path);
            (path, file)
        }
        (None, None) => return Err("give document (an open mesh document) or skeleton (a path)".into()),
    };
    let limit = write_limit(&file, bone, edit)?;
    let now = lock(&DRAWN).get(bone).map(|(t, _)| *t);
    let excess = match (limit, now) {
        (Some(l), Some(t)) => Some(l.excess(t)),
        _ => None,
    };
    Ok(object([
        ("skeleton", string(path)),
        ("bone", string(bone)),
        ("limit", limit.as_ref().map_or(Value::Null, limit_json)),
        ("turn", now.map_or(Value::Null, turn_json)),
        ("excess", excess.map_or(Value::Null, |e| float(f64::from(e)))),
        ("past", excess.map_or(Value::Null, |e| flag(e > limit_draw::PAST_DEGREES))),
    ]))
}

/// The menu's range sliders: knob name, label, which range, which end.
const RANGES: [(&str, &str, usize, usize); 6] = [
    ("limit_flex_lo", "Flex least", 0, 0),
    ("limit_flex_hi", "Flex most", 0, 1),
    ("limit_side_lo", "Side least", 1, 0),
    ("limit_side_hi", "Side most", 1, 1),
    ("limit_twist_lo", "Twist least", 2, 0),
    ("limit_twist_hi", "Twist most", 2, 1),
];

/// The menu's slider knobs, in the order the menu IDs take them.
pub const SLIDERS: [&str; 7] = ["limit_roll", "limit_flex_lo", "limit_flex_hi", "limit_side_lo", "limit_side_hi", "limit_twist_lo", "limit_twist_hi"];
/// The menu's choice knobs.
pub const DROPS: [&str; 2] = ["limit_bone", "limit_shape"];

/// The target document's skeleton path and skeleton, and the edited bone.
fn menu_target() -> Option<(PathBuf, Skeleton, Option<String>)> {
    let doc = target()?;
    // Every panel refresh asks for these controls, even with Limits hidden.
    // While a snapshot owns the store, show only the scene's clamp switch
    // and try again on the next frame. Never apply an edit to stale data.
    let path = {
        let native = match NATIVE.try_lock() {
            Ok(store) => store,
            Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        skeleton_path(native.as_ref()?.value(&doc).ok()?).ok()?
    };
    let path = document_root(&doc).join(path);
    let skeleton = skeleton_at(&path).ok()?;
    Some((path, skeleton, lock(&VIEW).edit.clone()))
}

/// The Limits tab's knobs: the bone, its shape, roll and six range ends, and
/// the clamp switch (`clamp`, `Scene.animation.limits`). Only the clamp when
/// the viewer shows no document with a skeleton.
#[must_use]
pub fn knobs(clamp: bool) -> Vec<Knob> {
    let mut knobs = vec![Knob {
        name: "limit_clamp".into(),
        label: "Clamp to limits".into(),
        value: f64::from(u8::from(clamp)),
        min: 0.0,
        max: 1.0,
        step: 1.0,
        choices: vec!["off".into(), "on".into()],
        text: if clamp { "on".into() } else { "off".into() },
    }];
    let Some((_, skeleton, edit)) = menu_target() else { return knobs };
    let mut names = vec!["none".to_owned()];
    names.extend(skeleton.bones.iter().map(|b| if b.limit.is_some() { b.name.clone() } else { format!("{} (no limit)", b.name) }));
    let at = edit.as_deref().and_then(|e| skeleton.bones.iter().position(|b| b.name == e)).map_or(0, |i| i + 1);
    let count = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    knobs.push(Knob { name: "limit_bone".into(), label: "Limit bone".into(), value: count(at), min: 0.0, max: count(names.len() - 1), step: 1.0, text: names[at].clone(), choices: names });
    let Some(limit) = edit.as_deref().and_then(|e| skeleton.bone(e)).and_then(|b| b.limit) else { return knobs };
    let cone = limit.shape == LimitShape::Cone;
    knobs.push(Knob {
        name: "limit_shape".into(),
        label: "Limit shape".into(),
        value: f64::from(u8::from(cone)),
        min: 0.0,
        max: 1.0,
        step: 1.0,
        choices: vec!["box".into(), "cone".into()],
        text: limit.shape.name().into(),
    });
    knobs.push(Knob::number("limit_roll", "Roll", f64::from(limit.roll), (-180.0, 180.0), 1.0, "°"));
    let ranges = [limit.flex, limit.side, limit.twist];
    for (name, label, axis, end) in RANGES {
        let (min, max) = if end == 0 { (-180.0, 0.0) } else { (0.0, 180.0) };
        knobs.push(Knob::number(name, label, f64::from(ranges[axis][end]), (min, max), 1.0, "°"));
    }
    knobs
}

/// Set a Limits knob. `None` when `name` is not one of them (`limit_clamp`
/// is the caller's: it is a scene setting).
pub fn set_knob(name: &str, value: f64) -> Option<Result<(), String>> {
    if !(SLIDERS.contains(&name) || DROPS.contains(&name)) {
        return None;
    }
    Some((|| {
        let (path, skeleton, edit) = menu_target().ok_or("the viewer shows no document with a skeleton")?;
        if name == "limit_bone" {
            let at = format!("{:.0}", value.max(0.0)).parse::<usize>().unwrap_or(0);
            let mut view = lock(&VIEW);
            match at.checked_sub(1).and_then(|i| skeleton.bones.get(i)) {
                None => {
                    view.edit = None;
                    view.bones.clear();
                }
                Some(bone) => {
                    view.edit = Some(bone.name.clone());
                    view.bones = if bone.limit.is_some() { vec![bone.name.clone()] } else { Vec::new() };
                    if bone.limit.is_none() {
                        // A bone with no limit gets the default one, so the sliders have something to edit.
                        drop(view);
                        write_limit(&path, &bone.name, &Edit::default())?;
                        lock(&VIEW).bones = vec![bone.name.clone()];
                    }
                }
            }
            bump();
            return Ok(());
        }
        let bone = edit.ok_or("choose a bone first (limit_bone)")?;
        let limit = skeleton.bone(&bone).and_then(|b| b.limit).ok_or_else(|| format!("{bone} has no limit"))?;
        let degrees = genos_math::f32_from_f64(value);
        let mut change = Edit::default();
        match name {
            "limit_shape" => change.shape = Some(if value >= 0.5 { LimitShape::Cone } else { LimitShape::Box }),
            "limit_roll" => change.roll = Some(degrees),
            _ => {
                let (_, _, axis, end) = RANGES.iter().copied().find(|r| r.0 == name).ok_or("unknown limit knob")?;
                let mut ranges = [limit.flex, limit.side, limit.twist];
                ranges[axis][end] = if end == 0 { degrees.min(0.0) } else { degrees.max(0.0) };
                (change.flex, change.side, change.twist) = (Some(ranges[0]), Some(ranges[1]), Some(ranges[2]));
            }
        }
        write_limit(&path, &bone, &change).map(|_| ())
    })())
}

#[cfg(test)]
mod tests {
    use super::{write_limit, Edit};
    use genos_assets::anim::{LimitShape, Skeleton};

    const SKELETON: &str = r#"{"format":"genos-skeleton","version":1,"bones":[{"name":"root","position":[0,0,0],"tail":[0,0.5,0]},{"name":"neck","parent":"root","position":[0,0.5,0],"tail":[0,0.7,0],"limit":{"shape":"box","flex":[-20,40],"side":[-15,15],"twist":[-30,30]}}]}"#;

    fn scratch(tag: &str) -> (String, std::path::PathBuf) {
        let rel = format!("genos-debug/limit-view-test/{tag}-{}.skeleton", std::process::id());
        let file = genos_scene_lib::repo_root().join(&rel);
        std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
        std::fs::write(&file, SKELETON).expect("write");
        (rel, file)
    }

    fn mcp(args: &str) -> Result<genos_mcp::json::Value, String> {
        let args = genos_mcp::json::parse(args).expect("args");
        crate::asset_tools::run("editor_anim_limit_edit", &args, "").expect("an asset tool")
    }

    #[test]
    fn the_limits_panel_keeps_drawing_while_a_mesh_opens() {
        // A snapshot has named the next document and still owns the store.
        // The panel runs on every frame, even when another tab is selected.
        let loading = super::lock(&super::NATIVE);
        let previous = super::lock(&super::LAST_DOC).replace("loading".into());
        let (tx, rx) = std::sync::mpsc::channel();
        let frame = std::thread::spawn(move || {
            let _ = tx.send(super::knobs(true));
        });
        let result = rx.recv_timeout(std::time::Duration::from_secs(2));
        *super::lock(&super::LAST_DOC) = previous;
        drop(loading);
        frame.join().expect("panel");
        let controls = result.expect("drawing the panel waited for the mesh worker");
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].name, "limit_clamp");
    }

    #[test]
    fn an_edit_writes_a_skeleton_that_reads_back() {
        let (rel, file) = scratch("edit");
        let reply = mcp(&format!(r#"{{"skeleton":"{rel}","bone":"neck","shape":"cone","flex":[-10,50]}}"#)).expect("edit");
        let flex = reply.get("limit").and_then(|l| l.get("flex")).and_then(genos_mcp::json::Value::as_array).map(|r| r.iter().filter_map(genos_mcp::json::Value::as_f64).collect::<Vec<_>>());
        assert_eq!(flex, Some(vec![-10.0, 50.0]), "{reply:?}");
        let back = Skeleton::from_json(&genos_mcp::json::parse(&std::fs::read_to_string(&file).expect("read")).expect("json")).expect("skeleton");
        let neck = back.bone("neck").and_then(|b| b.limit).expect("neck limit");
        assert_eq!((neck.shape, neck.flex, neck.side), (LimitShape::Cone, [-10.0, 50.0], [-15.0, 15.0]));
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn an_edit_whose_range_does_not_hold_zero_is_refused_and_the_file_kept() {
        let (rel, file) = scratch("refuse");
        let err = mcp(&format!(r#"{{"skeleton":"{rel}","bone":"neck","twist":[10,40]}}"#)).expect_err("a range without 0");
        assert!(err.contains("twist"), "{err}");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), SKELETON);
        assert!(write_limit(&rel, "no_such_bone", &Edit::default()).is_err());
        assert!(mcp(&format!(r#"{{"skeleton":"{rel}","bone":"neck","flex":[-10]}}"#)).is_err());
        std::fs::remove_file(&file).ok();
    }
}
