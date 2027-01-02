//! Light edits (see `Editable::light`): the commands whose undo step keeps
//! only the values they change.
//!
//! A select keeps the selection as it was. A brush stroke under a group lock,
//! a live mirror or a `within` scope does what the whole-copy path
//! (`Mesh::run_heavy`) does, in the same order, but reads only the vertices
//! the stroke wrote, so its cost follows the brush:
//!
//! 1. The stroke runs on the whole mesh.
//! 2. A mirrored group copies each moved vertex, mirrored, to its partner,
//!    or refuses the stroke.
//! 3. The lock puts each locked vertex back and scales each soft one by its
//!    weight.
//! 4. A live mirror moves the image of each moved kept vertex to its
//!    mirrored position, and puts each moved seam vertex back on the plane.
//!    The ids stay, where the whole-copy path rebuilds the derived half.
//!
//! The live mirror clips at the plane: a kept vertex that a stroke moves to
//! the plane or across it keeps its distance from the plane (it moves only
//! along the plane), and a seam vertex stays on the plane. The whole-copy
//! path instead welds a kept vertex that reaches the plane, splits a seam
//! vertex that leaves it, and deletes the faces that cross it: it changes
//! the faces. A sculpt stroke near the middle of a body then would change
//! the topology of the sculpt level. The reply's `live_mirror_clipped` counts
//! the clipped vertices of each kind.
//!
//! Every write goes through `Mesh::put_vertex`, so the delta holds all of
//! them, both halves of a mirror included, and a refusal puts them back. A
//! moved kept vertex with no image (two vertices share its mirrored
//! position, and the pairs were found by position) cannot be mirrored
//! exactly: that one edit keeps the whole document instead
//! (`Mesh::record_whole`) and rebuilds the derived half as the whole-copy
//! path does. Its reply says `live_mirror_rebuilt: true`.

use std::collections::{BTreeMap, HashMap};

use genos_json::{bool as json_bool, float, object, Value};

use super::{groups, run, size};
use crate::group_mirror::{LiveMirror, Mirror, Side};
use crate::vec3::{add, length, scale, sub, V3};
use crate::Mesh;

/// The commands that change only the selection or the saved selections.
pub(super) const SELECTING: [&str; 4] = ["select", "select_mode", "selection_save", "selection_load"];

/// Run one command of a light edit.
pub(super) fn run_light<'a>(
    mesh: &mut Mesh,
    command: &Value,
    lookup: &(dyn Fn(&str) -> Option<&'a Mesh> + 'a),
) -> Result<(String, Value), String> {
    let name = command.get("command").and_then(Value::as_str).unwrap_or("");
    if SELECTING.contains(&name) {
        mesh.note_selection();
        if let (true, Some(saved)) = (name == "selection_save", command.get("name").and_then(Value::as_str)) {
            mesh.note_saved(saved);
        }
        return run(mesh, command, lookup);
    }
    let scoped = name == "brush_stroke" && (!mesh.active_groups.is_empty() || mesh.live_mirror.is_some() || groups::group_scope(command)?.is_some());
    if !scoped {
        return run(mesh, command, lookup);
    }
    scoped_stroke(mesh, command, lookup)
}

/// The weights of a set of named groups.
enum Scope {
    /// No group is mirrored: read each vertex's weight from the groups.
    Names(Vec<String>),
    /// A group is mirrored, so both sides count: the union, worked out over
    /// every vertex as `Mesh::group_union` does.
    Union(BTreeMap<u64, f64>),
}

impl Scope {
    fn of(mesh: &Mesh, names: &[String]) -> Result<Self, String> {
        if names.iter().any(|n| mesh.group_mirror.contains_key(n)) {
            return mesh.group_union(names).map(Self::Union);
        }
        if let Some(missing) = names.iter().find(|n| !mesh.groups.contains_key(*n)) {
            return Err(format!("{missing} is not a group"));
        }
        Ok(Self::Names(names.to_vec()))
    }

    /// The vertex's largest weight in the groups; `None` when no group has it.
    fn weight(&self, mesh: &Mesh, v: u64) -> Option<f64> {
        match self {
            Self::Names(names) => names.iter().filter_map(|n| mesh.groups.get(n).and_then(|g| g.get(&v))).copied().reduce(f64::max).map(|w| w.max(0.0)),
            Self::Union(weights) => weights.get(&v).copied(),
        }
    }
}

/// What may move: the active groups, the command's `within` groups and the
/// live mirror's kept half, as `Mesh::run_heavy` works them out.
struct Weights {
    active: Option<Scope>,
    within: Option<Scope>,
    live: Option<LiveMirror>,
}

impl Weights {
    /// The weight of `v`, which was at `before` when the command began: 0
    /// is locked, 1 is free.
    fn of(&self, mesh: &Mesh, v: u64, before: V3) -> f64 {
        if self.live.is_some_and(|live| live.side(before) == Side::Derived) {
            return 0.0;
        }
        let weight = match (&self.active, &self.within) {
            (Some(active), Some(within)) => within.weight(mesh, v).zip(active.weight(mesh, v)).map(|(w, d)| w.min(d)),
            (Some(scope), None) | (None, Some(scope)) => scope.weight(mesh, v),
            (None, None) => Some(1.0),
        };
        weight.unwrap_or(0.0)
    }
}

fn same(a: V3, b: V3) -> bool {
    a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn flipped(p: V3, axis: usize) -> V3 {
    let mut out = p;
    out[axis] = -out[axis];
    out
}

/// Write `to` at `v`, and note the move for the brush index.
fn put(mesh: &mut Mesh, moves: &mut Vec<(u64, V3, V3)>, v: u64, to: V3) {
    if let Some(from) = mesh.model.vertices.get(&v).copied() {
        if !same(from, to) {
            mesh.put_vertex(v, to);
            moves.push((v, from, to));
        }
    }
}

/// The vertices the command moved: each with where it began and where it is.
fn moved(mesh: &Mesh, log: &HashMap<u64, V3>) -> Vec<(u64, V3, V3)> {
    let mut out: Vec<(u64, V3, V3)> = log.iter().filter_map(|(v, was)| mesh.model.vertices.get(v).filter(|now| !same(**now, *was)).map(|now| (*v, *was, *now))).collect();
    out.sort_unstable_by_key(|(v, _, _)| *v);
    out
}

fn push(reply: &mut Value, key: &str, value: Value) {
    if let Value::Object(pairs) = reply {
        pairs.push((key.into(), value));
    }
}

/// Tell the brush index about writes made after the stroke's dabs.
fn follow(mesh: &mut Mesh, moves: &[(u64, V3, V3)]) {
    if moves.is_empty() {
        return;
    }
    let cache = std::mem::take(&mut mesh.sculpt_index);
    cache.follow(mesh, moves);
    mesh.sculpt_index = cache;
}

/// A brush stroke under a group lock, a live mirror or `within`.
fn scoped_stroke<'a>(
    mesh: &mut Mesh,
    command: &Value,
    lookup: &(dyn Fn(&str) -> Option<&'a Mesh> + 'a),
) -> Result<(String, Value), String> {
    let within = groups::group_scope(command)?;
    let named: Vec<String> = mesh.active_groups.iter().chain(within.iter().flatten()).cloned().collect();
    let mirrors: Vec<Mirror> = named.iter().filter_map(|n| mesh.group_mirror.get(n).copied()).collect();
    if mirrors.windows(2).any(|pair| pair[0] != pair[1]) {
        return Err("the active groups are mirrored across different axes or tolerances; use one".into());
    }
    let weights = Weights {
        active: if mesh.active_groups.is_empty() { None } else { Some(Scope::of(mesh, &mesh.active_groups)?) },
        within: within.as_deref().map(|names| Scope::of(mesh, names)).transpose()?,
        live: mesh.live_mirror,
    };
    // The live mirror's images and a mirrored group's partners come from the
    // positions before the stroke, as the whole-copy path reads them from
    // its copy.
    if let Some(live) = mesh.live_mirror {
        mesh.prime_live_pairs(live);
    }
    let partners = mirrors.first().map(|m| (*m, mesh.mirror_partners(m.axis, m.tolerance)));
    let mut plain = command.clone();
    if let Value::Object(pairs) = &mut plain {
        pairs.retain(|(k, _)| k != "within");
    }
    mesh.begin_command_log();
    let ran = run(mesh, &plain, lookup).and_then(|(label, mut reply)| {
        let mut moves: Vec<(u64, V3, V3)> = Vec::new();
        if let Some((mirror, partners)) = &partners {
            let copied = mirror_group_edit(mesh, &mut moves, *mirror, partners, &weights)?;
            push(&mut reply, "mirrored_vertices", size(copied));
        }
        Ok((label, reply, moves))
    });
    let log = mesh.end_command_log();
    let (label, mut reply, mut moves) = ran?;
    let (held, most) = hold_lock(mesh, &mut moves, &log, &weights);
    if held > 0 && moved(mesh, &log).is_empty() {
        return Err(mesh.fully_held_refusal(&named, held));
    }
    if held > 0 {
        push(&mut reply, "locked_held", object([("vertices", size(held)), ("max_distance", float(most))]));
    }
    follow(mesh, &moves);
    if let Some(live) = mesh.live_mirror {
        let edited = moved(mesh, &log);
        if !edited.is_empty() {
            match mirror_live(mesh, live, &edited)? {
                Ok((images, clipped)) => {
                    push(&mut reply, "live_mirrored", size(images));
                    push(&mut reply, "live_mirror_rebuilt", json_bool(false));
                    if clipped.any() {
                        push(&mut reply, "live_mirror_clipped", clipped.to_json());
                    }
                }
                Err(no_image) => {
                    push(&mut reply, "live_mirrored", size(0));
                    push(&mut reply, "live_mirror_rebuilt", json_bool(true));
                    push(&mut reply, "live_mirror_no_image", size(no_image));
                }
            }
        }
    }
    Ok((label, reply))
}

/// Symmetric editing of a mirrored group, as `Mesh::symmetric_edit`, over
/// the vertices the stroke moved. Its writes stay in the command log, so the
/// lock reads them too.
fn mirror_group_edit(mesh: &mut Mesh, moves: &mut Vec<(u64, V3, V3)>, mirror: Mirror, partners: &BTreeMap<u64, u64>, weights: &Weights) -> Result<usize, String> {
    let log = mesh.command_log();
    let edited = moved(mesh, &log);
    let was_moved = |v: &u64| log.get(v).zip(mesh.model.vertices.get(v)).is_some_and(|(old, new)| !same(*old, *new));
    let (mut unmatched, mut locked, mut asymmetric) = (Vec::new(), Vec::new(), Vec::new());
    let mut writes: Vec<(u64, V3)> = Vec::new();
    for (v, _, new) in &edited {
        let Some(&other) = partners.get(v) else {
            unmatched.push(*v);
            continue;
        };
        if other == *v {
            let mut flat = *new;
            flat[mirror.axis] = 0.0;
            writes.push((*v, flat));
            continue;
        }
        let target = flipped(*new, mirror.axis);
        let before = log.get(&other).or_else(|| mesh.model.vertices.get(&other)).copied().unwrap_or([0.0; 3]);
        if weights.of(mesh, other, before) <= 0.0 {
            locked.push(other);
        } else if was_moved(&other) {
            if mesh.model.vertices.get(&other).is_some_and(|q| length(sub(*q, target)) > mirror.tolerance) {
                asymmetric.push(*v);
            }
        } else {
            writes.push((other, target));
        }
    }
    if !(unmatched.is_empty() && locked.is_empty() && asymmetric.is_empty()) {
        let list = |ids: &[u64]| format!("{} ({:?}{})", ids.len(), &ids[..ids.len().min(20)], if ids.len() > 20 { ", ..." } else { "" });
        return Err(format!(
            "refused the whole edit, nothing applied: {} moved vertices have no mirror partner, {} partners are locked, {} moved differently from their partner",
            list(&unmatched),
            list(&locked),
            list(&asymmetric)
        ));
    }
    let count = writes.len();
    for (v, p) in writes {
        put(mesh, moves, v, p);
    }
    Ok(count)
}

/// The lock, as `Mesh::enforce_lock`, over the vertices the command wrote:
/// a locked vertex goes back bit for bit, a soft one keeps its weight of the
/// move. The count put back and the farthest any had moved.
fn hold_lock(mesh: &mut Mesh, moves: &mut Vec<(u64, V3, V3)>, log: &HashMap<u64, V3>, weights: &Weights) -> (usize, f64) {
    let (mut held, mut most) = (0, 0.0_f64);
    for (v, old, new) in moved(mesh, log) {
        let weight = weights.of(mesh, v, old);
        if weight >= 1.0 {
            continue;
        }
        if weight <= 0.0 {
            held += 1;
            most = most.max(length(sub(new, old)));
            put(mesh, moves, v, old);
        } else {
            put(mesh, moves, v, add(old, scale(sub(new, old), weight)));
        }
    }
    (held, most)
}

/// The vertices a live mirror clipped at the plane, of each kind. The
/// reply's `live_mirror_clipped`.
#[derive(Default)]
struct Clipped {
    /// Kept vertices the stroke moved to within half the weld distance of
    /// the plane.
    onto_plane: usize,
    /// Kept vertices the stroke moved across the plane.
    across: usize,
    /// Seam vertices the stroke moved farther than half the weld distance
    /// from the plane.
    off_plane: usize,
}

impl Clipped {
    fn any(&self) -> bool {
        self.onto_plane + self.across + self.off_plane > 0
    }

    fn to_json(&self) -> Value {
        object([("onto_plane", size(self.onto_plane)), ("across", size(self.across)), ("off_plane", size(self.off_plane))])
    }
}

/// The live mirror after a stroke moved `edited` (id, before, now): each
/// moved kept vertex's image goes to its mirrored position, and each moved
/// seam vertex back onto the plane, clipped as the module says. The images
/// moved and the clipped vertices, or (`Err`) the count of moved kept
/// vertices with no image: then the edit keeps the whole document and the
/// derived half is rebuilt, as the whole-copy path does.
fn mirror_live(mesh: &mut Mesh, live: LiveMirror, edited: &[(u64, V3, V3)]) -> Result<Result<(usize, Clipped), usize>, String> {
    mesh.prime_live_pairs(live);
    let empty = HashMap::new();
    let pairs = mesh.live_pairs.get(live).unwrap_or(&empty);
    let mut clipped = Clipped::default();
    let (mut no_image, mut images) = (0, 0);
    let mut writes: Vec<(u64, V3)> = Vec::with_capacity(edited.len() * 2);
    for (v, old, new) in edited {
        match live.side(*old) {
            Side::Kept => {
                let mut at = *new;
                match live.side(*new) {
                    Side::Kept => {}
                    Side::Seam => clipped.onto_plane += 1,
                    Side::Derived => clipped.across += 1,
                }
                if live.side(at) != Side::Kept {
                    at[live.axis] = old[live.axis];
                    writes.push((*v, at));
                }
                match pairs.get(v) {
                    Some(image) => {
                        writes.push((*image, flipped(at, live.axis)));
                        images += 1;
                    }
                    None => no_image += 1,
                }
            }
            Side::Seam => {
                if live.side(*new) != Side::Seam {
                    clipped.off_plane += 1;
                }
                let mut on = *new;
                on[live.axis] = 0.0;
                writes.push((*v, on));
            }
            // The lock held it; it did not move.
            Side::Derived => {}
        }
    }
    if no_image > 0 {
        mesh.record_whole();
        mesh.rebuild_live_mirror(live)?;
        mesh.prune_selection();
        mesh.prune_groups();
        mesh.sculpt_index.distrust();
        // The pairs the rebuild made stay; no store settle follows a light edit.
        mesh.live_pairs.settle(false);
        return Ok(Err(no_image));
    }
    let mut moves = Vec::with_capacity(writes.len());
    for (v, p) in writes {
        put(mesh, &mut moves, v, p);
    }
    follow(mesh, &moves);
    Ok(Ok((images, clipped)))
}
