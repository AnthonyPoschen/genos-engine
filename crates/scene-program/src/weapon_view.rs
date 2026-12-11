//! The mesh viewer's weapon: a document that a `.weapon` mechanism drives
//! plays its mechanism alone (no character). The viewer lists a `weapon`
//! clip for it; this module keeps the weapon's state per open document, takes
//! the drawer's and MCP's actions (`command`), and poses the role bones, a
//! few pooled casings and a muzzle-flash marker by dual quaternions (`pose`).
//!
//! Casings and the flash are cosmetic and local: they come from the fire
//! events, as on a client. While unused they are parked inside a solid part
//! (the mechanism's `park` point), because a dual quaternion cannot hide a
//! vertex.

use std::collections::BTreeMap;
use std::path::Path;

use genos_mcp::json::{array, bool as flag, float, int, object, string, Value};
use genos_scene::{MeshSnapshot, SnapshotBone, SnapshotClip, SnapshotPose};
use genos_weapons::casing::{self, Casing};
use genos_weapons::motion::{self, Rigid};
use genos_weapons::state::{Bolt, Chamber, Event, Outcome, WeaponState};
use genos_weapons::{Action, Mechanism, Role};

/// The clip name the viewer lists for a weapon document.
pub const CLIP: &str = "weapon";
/// Casings drawn at once.
const CASINGS: usize = 4;
/// Seconds the muzzle-flash marker shows after a shot.
const FLASH_SECONDS: f64 = 0.03;
const BRASS: [f32; 3] = [0.72, 0.52, 0.2];
const FLASH: [f32; 3] = [1.0, 0.78, 0.3];

struct View {
    mech: Mechanism,
    state: WeaponState,
    now: f64,
    last_time: f32,
    /// Deferred events: (tick, event).
    queue: Vec<(u32, Event)>,
    casings: Vec<Casing>,
    flashes: Vec<f64>,
    overrides: Vec<(Role, f64)>,
    bones: Vec<String>,
    park: [f64; 3],
    port: [f64; 3],
    muzzle: [f64; 3],
    ground: f64,
    log: Vec<String>,
}

static VIEWS: std::sync::Mutex<BTreeMap<String, View>> = std::sync::Mutex::new(BTreeMap::new());

fn views() -> std::sync::MutexGuard<'static, BTreeMap<String, View>> {
    VIEWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn f32s<const N: usize>(v: [f64; N]) -> [f32; N] {
    v.map(genos_math::f32_from_f64)
}

/// The mechanism under `root/assets/weapons/` whose mesh is the document with key `key`.
fn mechanism_for(root: &Path, key: &str) -> Option<Mechanism> {
    let dir = std::fs::read_dir(root.join("assets/weapons")).ok()?;
    let mut paths: Vec<_> = dir.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "weapon")).collect();
    paths.sort();
    paths.into_iter().find_map(|p| Mechanism::parse(&std::fs::read_to_string(&p).ok()?).ok().filter(|m| m.mesh_key.as_deref() == Some(key)))
}

/// The mechanism that drives the open native document `name`.
///
/// # Errors
/// The document is not open, has no key, or no `.weapon` under `root` names it.
pub fn mechanism_named(name: &str, root: &Path) -> Result<Mechanism, String> {
    let key = {
        let native = crate::mesh_documents::tools::NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let store = native.as_ref().filter(|s| s.holds(name)).ok_or_else(|| format!("{name} is not an open native mesh"))?;
        let mesh = store.value(name)?;
        mesh.links.key.as_ref().map(|k| k.as_str().to_owned()).ok_or_else(|| format!("{name} has no key"))?
    };
    mechanism_for(root, &key).ok_or_else(|| format!("no .weapon under {}/assets/weapons drives {name}", root.display()))
}

fn socket_at(mesh: &genos_meshkernel::Mesh, name: Option<&str>) -> Option<[f64; 3]> {
    let name = name?;
    mesh.links.sockets.iter().find(|s| s.name == name).map(|s| s.position)
}

/// Add the weapon clip, the casing and flash bones and their geometry, when
/// a mechanism drives `mesh`. Keeps a playing weapon's state across edits.
pub fn dress(snapshot: &mut MeshSnapshot, name: &str, mesh: &genos_meshkernel::Mesh, root: &Path) {
    let Some(doc_key) = mesh.links.key.as_ref().map(|k| k.as_str().to_owned()) else { return };
    let Some(found) = mechanism_for(root, &doc_key) else {
        views().remove(name);
        return;
    };
    let ground = snapshot.positions.iter().map(|p| f64::from(p[1])).fold(f64::MAX, f64::min);
    let park = found.park;
    let port = socket_at(mesh, Some(&found.ejection.socket)).unwrap_or(park);
    let muzzle = socket_at(mesh, found.socket("muzzle")).unwrap_or(park);
    snapshot.clips.push(SnapshotClip { name: CLIP.into(), duration: 3600.0 });
    snapshot.held_maps.push(genos_scene::SnapshotMaps::default());
    let set = u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX);
    snapshot.face_maps.resize(snapshot.faces.len(), 0);
    let (len, radius) = (found.ejection.length, found.ejection.radius);
    for k in 0..CASINGS {
        let joint = add_bone(snapshot, &format!("casing_{k}"), park);
        // An eight-sided case along z, centred on the park point.
        let ring: Vec<[f64; 2]> = (0..8).map(|i| (std::f64::consts::TAU * f64::from(i) / 8.0).sin_cos()).map(|(s, c)| [c * radius, s * radius]).collect();
        let mut verts = Vec::new();
        for z in [-len * 0.5, len * 0.5] {
            verts.extend(ring.iter().map(|r| [park[0] + r[0], park[1] + r[1], park[2] + z]));
        }
        let mut faces: Vec<Vec<usize>> = (0..8).map(|i| vec![i, (i + 1) % 8, 8 + (i + 1) % 8, 8 + i]).collect();
        faces.push((0..8).rev().collect());
        faces.push((8..16).collect());
        append(snapshot, joint, &verts, &faces, BRASS, set);
    }
    let joint = add_bone(snapshot, "muzzle_flash", park);
    let (w, l) = (0.009, 0.03);
    let verts = vec![
        [park[0] - w, park[1], park[2]], [park[0] + w, park[1], park[2]], [park[0] + w * 0.3, park[1], park[2] + l], [park[0] - w * 0.3, park[1], park[2] + l],
        [park[0], park[1] - w, park[2]], [park[0], park[1] + w, park[2]], [park[0], park[1] + w * 0.3, park[2] + l], [park[0], park[1] - w * 0.3, park[2] + l],
    ];
    let faces = vec![vec![0, 1, 2, 3], vec![3, 2, 1, 0], vec![4, 5, 6, 7], vec![7, 6, 5, 4]];
    append(snapshot, joint, &verts, &faces, FLASH, set);
    let bones = snapshot.bones.iter().map(|b| b.name.clone()).collect();
    let mut all = views();
    if let Some(view) = all.get_mut(name).filter(|v| v.mech.key == found.key) {
        view.bones = bones;
        view.mech = found;
        (view.park, view.port, view.muzzle, view.ground) = (park, port, muzzle, ground);
    } else {
        let state = WeaponState::loaded(&found);
        all.insert(
            name.to_owned(),
            View { mech: found, state, now: 0.0, last_time: 0.0, queue: Vec::new(), casings: Vec::new(), flashes: Vec::new(), overrides: Vec::new(), bones, park, port, muzzle, ground, log: Vec::new() },
        );
    }
}

fn add_bone(snapshot: &mut MeshSnapshot, name: &str, at: [f64; 3]) -> u16 {
    snapshot.bones.push(SnapshotBone { name: name.to_owned(), head: f32s(at), tail: None, parent: None });
    u16::try_from(snapshot.bones.len() - 1).unwrap_or(u16::MAX)
}

fn append(snapshot: &mut MeshSnapshot, joint: u16, verts: &[[f64; 3]], faces: &[Vec<usize>], color: [f32; 3], set: u16) {
    let base = snapshot.positions.len();
    for v in verts {
        snapshot.positions.push(f32s(*v));
        snapshot.weights.push(Some((u32::from(joint), 1.0)));
        snapshot.skin_influences.push(([joint, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }
    for f in faces {
        snapshot.faces.push(f.iter().filter_map(|i| u32::try_from(base + i).ok()).collect());
        snapshot.face_maps.push(set);
        if !snapshot.face_colors.is_empty() {
            snapshot.face_colors.push(Some(color));
        }
        if !snapshot.face_uvs.is_empty() {
            snapshot.face_uvs.push(Vec::new());
        }
    }
}

/// Move the clock to `time` (the viewer's clip time): a step back or a long
/// jump does not move it, so a loop or a restart keeps the weapon's own time.
fn advance(view: &mut View, time: f32) {
    let dt = f64::from(time - view.last_time);
    view.last_time = time;
    if (0.0..0.25).contains(&dt) {
        view.now += dt;
    }
    let tick = view.mech.tick_at(view.now);
    view.queue.sort_by_key(|(t, _)| *t);
    while view.queue.first().is_some_and(|(t, _)| *t <= tick) {
        let (t, e) = view.queue.remove(0);
        apply(view, e, t);
    }
}

fn apply(view: &mut View, event: Event, tick: u32) -> Outcome {
    let out = view.state.apply(&view.mech, event, tick);
    if out == Outcome::Started(Action::Fire) {
        let at = f64::from(tick) / f64::from(view.mech.tick_hz);
        view.casings.push(casing::spawn(&view.mech, view.port, view.state.shots, at + view.mech.cycle.seconds * view.mech.cycle.eject_at));
        if view.casings.len() > CASINGS {
            view.casings.remove(0);
        }
        view.flashes = vec![at];
    }
    if out == Outcome::Started(Action::Rack) && view.state.current.is_some_and(|c| c.ejected != Chamber::Empty) {
        let at = f64::from(tick) / f64::from(view.mech.tick_hz) + view.mech.durations.rack * 0.5;
        view.casings.push(casing::spawn(&view.mech, view.port, view.state.shots.wrapping_add(0x8000_0000), at));
        if view.casings.len() > CASINGS {
            view.casings.remove(0);
        }
    }
    view.log.push(format!("{event:?} -> {out:?}"));
    if view.log.len() > 8 {
        view.log.remove(0);
    }
    out
}

/// The weapon document `name` posed at `time` seconds of the weapon clip.
///
/// # Errors
/// No mechanism drives `name`.
pub fn pose(name: &str, time: f32) -> Result<SnapshotPose, String> {
    let mut all = views();
    let view = all.get_mut(name).ok_or_else(|| format!("{name} has no weapon mechanism"))?;
    advance(view, time);
    let values = motion::role_values(&view.mech, &view.state, view.now, &view.overrides);
    let mut rigid: BTreeMap<String, Rigid> = motion::bone_transforms(&view.mech, &values).into_iter().collect();
    for (k, c) in view.casings.iter().enumerate() {
        if let Some(at) = casing::at(c, view.ground, view.now) {
            rigid.insert(format!("casing_{k}"), casing::transform(c, &at, view.park));
        }
    }
    if view.flashes.iter().any(|t| (0.0..FLASH_SECONDS).contains(&(view.now - t))) {
        let to = [view.muzzle[0] - view.park[0], view.muzzle[1] - view.park[1], view.muzzle[2] - view.park[2] + 0.004];
        rigid.insert("muzzle_flash".into(), Rigid { rot: Rigid::IDENTITY.rot, trans: to });
    }
    let bone_dual_quats = view
        .bones
        .iter()
        .map(|b| {
            let [q, d] = rigid.get(b).copied().unwrap_or(Rigid::IDENTITY).dual_quat();
            [f32s(q), f32s(d)]
        })
        .collect();
    Ok(SnapshotPose { positions: Vec::new(), bones: Vec::new(), bone_dual_quats, limit_lines: Vec::new() })
}

fn chamber_name(c: Chamber) -> &'static str {
    match c {
        Chamber::Empty => "empty",
        Chamber::Loaded => "loaded",
        Chamber::Spent => "spent",
    }
}

fn state_json(view: &View, outcome: Option<String>) -> Value {
    let values = motion::role_values(&view.mech, &view.state, view.now, &view.overrides);
    let s = &view.state;
    object([
        ("weapon", string(view.mech.name.clone())),
        ("mag", s.mag.map_or(Value::Null, |n| int(i64::from(n)))),
        ("capacity", int(i64::from(view.mech.capacity))),
        ("chamber", string(chamber_name(s.chamber))),
        ("bolt", string(if s.bolt == Bolt::LockedBack { "locked_back" } else { "forward" })),
        ("selector", string(view.mech.detents.get(usize::from(s.selector)).map_or("?", |d| d.name.as_str()))),
        ("detents", array(view.mech.detents.iter().map(|d| string(d.name.clone())).collect())),
        ("action", s.current.filter(|_| s.busy(&view.mech, view.mech.tick_at(view.now))).map_or(Value::Null, |c| string(c.action.name()))),
        ("reload", string(s.reload_kind())),
        ("shots", int(i64::from(s.shots))),
        ("time", float(view.now)),
        ("casings", int(i64::try_from(view.casings.iter().filter(|c| casing::at(c, view.ground, view.now).is_some()).count()).unwrap_or(0))),
        (
            "roles",
            array(
                view.mech
                    .roles
                    .iter()
                    .map(|r| {
                        let v = values.iter().find(|(x, _)| *x == r.role).map_or(r.rest, |(_, v)| *v);
                        object([
                            ("role", string(r.role.name())),
                            ("value", float((v * 1e6).round() / 1e6)),
                            ("min", float(r.travel[0])),
                            ("max", float(r.travel[1])),
                            ("unit", string(if r.motion == genos_weapons::Motion::Slide { "m" } else { "deg" })),
                            ("held", flag(view.overrides.iter().any(|(x, _)| *x == r.role))),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("outcome", outcome.map_or(Value::Null, string)),
        ("log", array(view.log.iter().cloned().map(string).collect())),
    ])
}

fn outcome_name(o: Outcome) -> String {
    match o {
        Outcome::Started(a) => a.name().to_owned(),
        Outcome::Set => "set".into(),
        Outcome::Refused(r) => format!("refused: {}", r.name()),
    }
}

/// Run one weapon action on the document `name` and reply with its state:
/// `{}` reads it; `{action: fire | empty | mag_out | mag_in | rack |
/// bolt_catch | selector | reset, rounds, detent, count}`; `{part: ROLE,
/// value: V | null}` holds a part at a value (a slider) or lets it go;
/// `{clear_parts: true}` lets every part go.
///
/// # Errors
/// No mechanism drives `name`, or the action, part or detent is unknown.
pub fn command(name: &str, args: &Value) -> Result<Value, String> {
    let mut all = views();
    let Some(view) = all.get_mut(name) else {
        drop(all);
        // A character: the weapon it holds.
        return crate::held_weapon::command(name, args);
    };
    crate::weapon_finish::command(name, args, view.mech.finish)?;
    let tick = view.mech.tick_at(view.now);
    let cycle = view.mech.ticks(view.mech.cycle.seconds) + 1;
    let mut outcome = None;
    if let Some(action) = args.get("action").and_then(Value::as_str) {
        let first = match action {
            "fire" => {
                let count = args.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 60);
                let auto = view.mech.detents.get(usize::from(view.state.selector)).is_some_and(|d| d.auto);
                let gap = if auto { view.mech.tick_at(60.0 / view.mech.cycle.rate_rpm.max(1.0)).max(cycle) } else { view.mech.tick_at(0.15).max(cycle + 1) };
                let out = apply(view, Event::Fire, tick);
                for k in 1..count {
                    let at = tick + gap * u32::try_from(k).unwrap_or(0);
                    if !auto {
                        view.queue.push((at - 1, Event::TriggerRelease));
                    }
                    view.queue.push((at, Event::Fire));
                }
                let last = tick + gap * u32::try_from(count - 1).unwrap_or(0);
                view.queue.push((last + cycle, Event::TriggerRelease));
                out
            }
            "empty" => {
                // The rounds left are fired off: the magazine is empty, and
                // the shot of the chambered round locks the bolt open.
                if view.state.mag.is_some() {
                    view.state.mag = Some(0);
                }
                view.state.trigger_reset = true;
                let out = apply(view, Event::Fire, tick);
                view.queue.push((tick + cycle, Event::TriggerRelease));
                out
            }
            "mag_out" => apply(view, Event::MagOut, tick),
            "mag_in" => {
                let rounds = args.get("rounds").and_then(Value::as_u64).map_or(view.mech.capacity, |r| u16::try_from(r).unwrap_or(u16::MAX));
                apply(view, Event::MagIn(rounds), tick)
            }
            "rack" => apply(view, Event::Rack, tick),
            "bolt_catch" => apply(view, Event::BoltCatchRelease, tick),
            "release" => apply(view, Event::TriggerRelease, tick),
            "selector" => {
                let next = match args.get("detent").and_then(Value::as_str) {
                    Some(d) => view.mech.detent(d).ok_or_else(|| format!("no detent {d}"))?,
                    None => u8::try_from((usize::from(view.state.selector) + 1) % view.mech.detents.len()).unwrap_or(0),
                };
                apply(view, Event::Selector(next), tick)
            }
            "clear_parts" => {
                view.overrides.clear();
                Outcome::Set
            }
            "reset" => {
                view.state = WeaponState::loaded(&view.mech);
                view.queue.clear();
                view.casings.clear();
                view.flashes.clear();
                view.overrides.clear();
                Outcome::Set
            }
            other => return Err(format!("{other} is not a weapon action; the actions are fire, empty, mag_out, mag_in, rack, bolt_catch, release, selector, clear_parts, reset")),
        };
        outcome = Some(outcome_name(first));
    }
    if let Some(part) = args.get("part").and_then(Value::as_str) {
        let role = Role::parse(part)?;
        let rig = view.mech.rig(role).ok_or_else(|| format!("{} has no {part}", view.mech.name))?;
        view.overrides.retain(|(r, _)| *r != role);
        if let Some(v) = args.get("value").and_then(Value::as_f64) {
            view.overrides.push((role, v.clamp(rig.travel[0], rig.travel[1])));
        }
    }
    if args.get("clear_parts").and_then(Value::as_bool) == Some(true) {
        view.overrides.clear();
    }
    let reply = state_json(view, outcome);
    let Value::Object(mut pairs) = reply else { return Ok(reply) };
    pairs.push(("finish".to_owned(), crate::weapon_finish::json(name, view.mech.finish)));
    Ok(Value::Object(pairs))
}
