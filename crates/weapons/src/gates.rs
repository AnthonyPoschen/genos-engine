//! Gates on a mechanism and its mesh: travel, intersections over the full
//! cycle, lock-open on the last round, the reload rules, and the casing
//! throw against the firer's face. The debug binary (`debug/weapons`) prints
//! them; each must fail on a broken setup (see the tests).

use std::collections::BTreeSet;

use crate::casing;
use crate::doc::MeshDoc;
use crate::mechanism::{Mechanism, Role};
use crate::motion::{self, Rigid};
use crate::state::{Bolt, Chamber, Event, Outcome, WeaponState};

/// One gate's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn gate(name: &str, ok: bool, detail: String) -> Gate {
    Gate { name: name.to_owned(), ok, detail }
}

/// One tick of a scenario.
#[derive(Clone, Debug)]
pub struct Sample {
    pub tick: u32,
    pub state: WeaponState,
    pub values: Vec<(Role, f64)>,
    pub raw: Vec<(Role, f64)>,
    /// Events applied at this tick and what they did.
    pub events: Vec<(Event, Outcome)>,
}

/// The standard scenario: one round in the magazine and one chambered; fire,
/// fire the last round (lock open), magazine out, a full one in, bolt catch,
/// rack (eject a live round), every selector detent. Seconds from 0.
#[must_use]
pub fn full_cycle(mech: &Mechanism) -> (WeaponState, Vec<(f64, Event)>, f64) {
    let mut start = WeaponState::loaded(mech);
    start.mag = Some(1);
    let mut events = vec![
        (0.05, Event::Fire),
        (0.20, Event::TriggerRelease),
        (0.25, Event::Fire),
        (0.40, Event::TriggerRelease),
        (0.45, Event::MagOut),
        (0.45 + mech.durations.mag_out + 0.05, Event::MagIn(mech.capacity)),
    ];
    let t = 0.45 + mech.durations.mag_out + mech.durations.mag_in + 0.15;
    events.push((t, Event::BoltCatchRelease));
    let t = t + mech.durations.release + 0.1;
    events.push((t, Event::Rack));
    let mut t = t + mech.durations.rack + 0.1;
    for (i, _) in mech.detents.iter().enumerate() {
        if let Ok(i) = u8::try_from(i) {
            events.push((t, Event::Selector(i)));
            t += 0.05;
        }
    }
    let selector = start.selector;
    events.push((t, Event::Selector(selector)));
    (start, events, t + 0.1)
}

/// Run events (seconds) from `start` and sample every tick to `end` seconds.
#[must_use]
pub fn run(mech: &Mechanism, start: WeaponState, events: &[(f64, Event)], end: f64) -> Vec<Sample> {
    let mut state = start;
    let mut out = Vec::new();
    let last = mech.tick_at(end);
    let mut pending: Vec<(u32, Event)> = events.iter().map(|(t, e)| (mech.tick_at(*t), *e)).collect();
    pending.sort_by_key(|(t, _)| *t);
    let mut next = 0;
    for tick in 0..=last {
        let mut applied = Vec::new();
        while next < pending.len() && pending[next].0 <= tick {
            let e = pending[next].1;
            applied.push((e, state.apply(mech, e, tick)));
            next += 1;
        }
        let now = f64::from(tick) / f64::from(mech.tick_hz);
        out.push(Sample {
            tick,
            state,
            values: motion::role_values(mech, &state, now, &[]),
            raw: motion::role_values_unclamped(mech, &state, now, &[]),
            events: applied,
        });
    }
    out
}

/// Every role's value stays inside its travel over the samples.
#[must_use]
pub fn travel(mech: &Mechanism, samples: &[Sample]) -> Gate {
    let mut worst: Option<(String, u32, f64)> = None;
    for s in samples {
        for (role, v) in &s.raw {
            let Some(rig) = mech.rig(*role) else { continue };
            let over = (rig.travel[0] - v).max(v - rig.travel[1]);
            if over > 1e-9 && worst.as_ref().is_none_or(|w| over > w.2) {
                worst = Some((role.name().to_owned(), s.tick, over));
            }
        }
    }
    match worst {
        None => gate("travel", true, format!("{} ticks, every role inside its travel", samples.len())),
        Some((role, tick, over)) => gate("travel", false, format!("{role} {over:.4} past its travel at tick {tick}")),
    }
}

fn tri_box(t: &[[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in t {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn boxes_meet(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The segment `p`-`q` passes through the inside of triangle `t` (a touch
/// within `eps` of an edge or an end does not count).
#[expect(clippy::many_single_char_names, reason = "vector and quaternion algebra in its usual letters")]
fn segment_hits(p: [f64; 3], q: [f64; 3], t: &[[f64; 3]; 3], eps: f64) -> bool {
    let d = sub(q, p);
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let h = cross(d, e2);
    let a = dot(e1, h);
    if a.abs() < 1e-14 {
        return false;
    }
    let f = 1.0 / a;
    let s = sub(p, t[0]);
    let u = f * dot(s, h);
    let qv = cross(s, e1);
    let v = f * dot(d, qv);
    let w = f * dot(e2, qv);
    u > eps && v > eps && u + v < 1.0 - eps && w > eps && w < 1.0 - eps
}

/// Triangles `a` and `b` cross (an edge of one passes through the other).
#[must_use]
pub fn triangles_cross(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> bool {
    let eps = 1e-6;
    (0..3).any(|k| segment_hits(a[k], a[(k + 1) % 3], b, eps)) || (0..3).any(|k| segment_hits(b[k], b[(k + 1) % 3], a, eps))
}

fn moved(tris: &[[[f64; 3]; 3]], r: &Rigid) -> Vec<[[f64; 3]; 3]> {
    tris.iter().map(|t| [r.apply(t[0]), r.apply(t[1]), r.apply(t[2])]).collect()
}

fn crossings(a: &[[[f64; 3]; 3]], b: &[[[f64; 3]; 3]]) -> usize {
    let bb: Vec<_> = b.iter().map(tri_box).collect();
    a.iter()
        .map(|ta| {
            let ba = tri_box(ta);
            b.iter().zip(&bb).filter(|(tb, boxb)| boxes_meet(&ba, boxb) && triangles_cross(ta, tb)).count()
        })
        .sum()
}

/// The transform each part takes at `values`: the bone of the role whose
/// parts list it, else none.
fn part_rigid(mech: &Mechanism, values: &[(Role, f64)], part: &str) -> Rigid {
    mech.roles
        .iter()
        .find(|r| r.parts.iter().any(|p| p == part))
        .map_or(Rigid::IDENTITY, |rig| {
            let v = values.iter().find(|(r, _)| *r == rig.role).map_or(rig.rest, |(_, v)| *v);
            motion::rig_transform(rig, v)
        })
}

/// No moving part crosses a part in its `clear_of` list at any sample.
/// Every listed part must exist in the mesh.
#[must_use]
pub fn intersections(mech: &Mechanism, doc: &MeshDoc, samples: &[Sample]) -> Gate {
    let mut missing = Vec::new();
    for rig in &mech.roles {
        for p in rig.parts.iter().chain(&rig.clear_of) {
            if !doc.parts.contains_key(p) {
                missing.push(format!("{}:{p}", rig.role.name()));
            }
        }
    }
    if !missing.is_empty() {
        return gate("intersections", false, format!("parts not in the mesh: {}", missing.join(", ")));
    }
    let mut worst: Option<(String, u32, usize)> = None;
    let mut checked = 0usize;
    for rig in mech.roles.iter().filter(|r| !r.clear_of.is_empty()) {
        let own: BTreeSet<u64> = rig.parts.iter().flat_map(|p| doc.part_vertices(p)).collect();
        let tris = doc.triangles(&own);
        let others: Vec<(String, Vec<[[f64; 3]; 3]>)> = rig.clear_of.iter().map(|p| (p.clone(), doc.triangles(&doc.part_vertices(p)))).collect();
        for s in samples {
            let mine = moved(&tris, &part_rigid(mech, &s.values, &rig.parts[0]));
            for (name, other) in &others {
                let theirs = moved(other, &part_rigid(mech, &s.values, name));
                let n = crossings(&mine, &theirs);
                checked += 1;
                if n > 0 && worst.as_ref().is_none_or(|w| n > w.2) {
                    worst = Some((format!("{} x {name}", rig.role.name()), s.tick, n));
                }
            }
        }
    }
    match worst {
        None => gate("intersections", true, format!("{checked} part pairs over {} ticks, no crossing", samples.len())),
        Some((pair, tick, n)) => gate("intersections", false, format!("{pair}: {n} triangle crossings at tick {tick}")),
    }
}

/// Firing a magazine out: the bolt locks open on exactly the shot that
/// empties it, and only with a magazine in.
#[must_use]
pub fn lock_open(mech: &Mechanism) -> Gate {
    lock_open_with(mech, &mut |s, m, e, t| s.apply(m, e, t))
}

/// The state model step a gate drives: `WeaponState::apply`, or a broken
/// one for calibration.
pub type Step<'a> = dyn FnMut(&mut WeaponState, &Mechanism, Event, u32) -> Outcome + 'a;

/// [`lock_open`] over `step`.
pub fn lock_open_with(mech: &Mechanism, step: &mut Step<'_>) -> Gate {
    let mut s = WeaponState::loaded(mech);
    let mut tick = 0;
    let mut shots = 0u32;
    let gap = mech.ticks(mech.cycle.seconds) + 1;
    loop {
        let before = s.rounds();
        let out = step(&mut s, mech, Event::Fire, tick);
        step(&mut s, mech, Event::TriggerRelease, tick);
        tick += gap;
        if out != Outcome::Started(crate::state::Action::Fire) {
            break;
        }
        shots += 1;
        // With no hold-open (an AK) the bolt never stays back: the last
        // shot closes it on an empty chamber.
        let last = before == 1 && mech.hold_open;
        if (s.bolt == Bolt::LockedBack) != last {
            return gate("lock_open", false, format!("shot {shots} with {before} rounds left the bolt {:?}", s.bolt));
        }
        if before == 1 && !mech.hold_open && s.chamber != Chamber::Empty {
            return gate("lock_open", false, format!("the last shot left the chamber {:?}, not empty", s.chamber));
        }
        if shots > u32::from(mech.capacity) + 1 {
            return gate("lock_open", false, "fired more rounds than the weapon holds".into());
        }
    }
    let expected = u32::from(mech.capacity);
    if shots != expected {
        return gate("lock_open", false, format!("{shots} shots from a loaded weapon, not {expected}"));
    }
    // No magazine: the last round does not lock it open.
    let mut bare = WeaponState::loaded(mech);
    step(&mut bare, mech, Event::MagOut, 0);
    let after = mech.ticks(mech.durations.mag_out) + 1;
    step(&mut bare, mech, Event::Fire, after);
    if bare.bolt != Bolt::Forward || bare.chamber != Chamber::Empty {
        return gate("lock_open", false, "the last round with no magazine locked the bolt open".into());
    }
    if !mech.hold_open {
        return gate("lock_open", true, format!("{shots} shots, no hold-open: the bolt closed on an empty chamber after shot {shots}; no magazine: closed"));
    }
    gate("lock_open", true, format!("{shots} shots, locked open on shot {shots} only; no magazine: closed"))
}

/// Tactical (round chambered: fire after the magazine change) and empty
/// (bolt open: no fire until the bolt catch or a rack) reloads.
#[must_use]
pub fn reloads(mech: &Mechanism) -> Gate {
    reloads_with(mech, &mut |s, m, e, t| s.apply(m, e, t))
}

/// [`reloads`] over `step`.
pub fn reloads_with(mech: &Mechanism, step: &mut Step<'_>) -> Gate {
    let wait = |a: f64| mech.ticks(a) + 1;
    // Tactical.
    let mut s = WeaponState::loaded(mech);
    s.mag = Some(3);
    let mut t = 0;
    step(&mut s, mech, Event::MagOut, t);
    t += wait(mech.durations.mag_out);
    step(&mut s, mech, Event::MagIn(mech.capacity), t);
    t += wait(mech.durations.mag_in);
    if s.reload_kind() != "none" || step(&mut s, mech, Event::Fire, t) != Outcome::Started(crate::state::Action::Fire) {
        return gate("reloads", false, "a tactical reload did not leave the weapon ready".into());
    }
    // Empty.
    let mut s = WeaponState::loaded(mech);
    s.mag = Some(0);
    step(&mut s, mech, Event::Fire, 0);
    let mut t = wait(mech.cycle.seconds);
    if !mech.hold_open {
        return empty_reload_by_rack(mech, step, s, t);
    }
    if s.bolt != Bolt::LockedBack || s.reload_kind() != "empty" {
        return gate("reloads", false, "the last round did not leave an empty reload".into());
    }
    step(&mut s, mech, Event::TriggerRelease, t);
    step(&mut s, mech, Event::MagOut, t);
    t += wait(mech.durations.mag_out);
    step(&mut s, mech, Event::MagIn(mech.capacity), t);
    t += wait(mech.durations.mag_in);
    if step(&mut s, mech, Event::Fire, t) != Outcome::Refused(crate::state::Refusal::BoltOpen) {
        return gate("reloads", false, "an empty reload fired before the bolt went forward".into());
    }
    let mut by_rack = s;
    step(&mut s, mech, Event::BoltCatchRelease, t);
    step(&mut by_rack, mech, Event::Rack, t);
    let ok = |w: &WeaponState| w.chamber == Chamber::Loaded && w.bolt == Bolt::Forward && w.mag == Some(mech.capacity - 1);
    if !ok(&s) || !ok(&by_rack) {
        return gate("reloads", false, format!("after the bolt catch {s:?}, after a rack {by_rack:?}"));
    }
    gate("reloads", true, "tactical: ready after the magazine; empty: refused until the bolt catch or a rack, then ready".into())
}

/// The empty reload of a weapon with no hold-open: the last shot leaves the
/// bolt forward on an empty chamber (`rack`); a new magazine does not
/// chamber a round (the trigger only dry fires) until a rack.
fn empty_reload_by_rack(mech: &Mechanism, step: &mut Step<'_>, mut s: WeaponState, mut t: u32) -> Gate {
    let wait = |a: f64| mech.ticks(a) + 1;
    if s.bolt != Bolt::Forward || s.chamber != Chamber::Empty || s.reload_kind() != "rack" {
        return gate("reloads", false, format!("the last round (no hold-open) left {s:?}, not the bolt forward on an empty chamber"));
    }
    step(&mut s, mech, Event::TriggerRelease, t);
    step(&mut s, mech, Event::MagOut, t);
    t += wait(mech.durations.mag_out);
    step(&mut s, mech, Event::MagIn(mech.capacity), t);
    t += wait(mech.durations.mag_in);
    if step(&mut s, mech, Event::Fire, t) != Outcome::Started(crate::state::Action::DryFire) {
        return gate("reloads", false, "a new magazine chambered a round with no rack".into());
    }
    step(&mut s, mech, Event::TriggerRelease, t);
    t += wait(0.03);
    step(&mut s, mech, Event::Rack, t);
    if !(s.chamber == Chamber::Loaded && s.bolt == Bolt::Forward && s.mag == Some(mech.capacity - 1)) {
        return gate("reloads", false, format!("after the rack {s:?}"));
    }
    if crate::hands::reload_plan(&WeaponState { mag: Some(0), chamber: Chamber::Empty, ..WeaponState::loaded(mech) }) != [crate::hands::HandKind::MagTactical, crate::hands::HandKind::Rack] {
        return gate("reloads", false, "the empty reload plan is not a magazine change and a rack".into());
    }
    gate("reloads", true, "tactical: ready after the magazine; empty (no hold-open): dry fire until a rack, then ready; plan: magazine, rack".into())
}

/// The port socket's position in the weapon frame at `values`.
fn port(mech: &Mechanism, doc: &MeshDoc, values: &[(Role, f64)]) -> Option<[f64; 3]> {
    let s = doc.socket(&mech.ejection.socket)?;
    let rigid = s.bone.as_deref().and_then(|b| mech.roles.iter().find(|r| r.bone == b)).map_or(Rigid::IDENTITY, |rig| {
        let v = values.iter().find(|(r, _)| *r == rig.role).map_or(rig.rest, |(_, v)| *v);
        motion::rig_transform(rig, v)
    });
    Some(rigid.apply(s.position))
}

/// The casings of `shots` shots leave to the weapon's right (-x), and keep
/// the face clearance from the eye and the cheek over half a second.
#[must_use]
pub fn casings(mech: &Mechanism, doc: &MeshDoc, shots: u32) -> Gate {
    let Some(face) = &mech.face else {
        return gate("casings", false, "the weapon has no face reference".into());
    };
    let rest: Vec<(Role, f64)> = mech.roles.iter().map(|r| (r.role, r.rest)).collect();
    let Some(from) = port(mech, doc, &rest) else {
        return gate("casings", false, format!("no socket {}", mech.ejection.socket));
    };
    let ground = -1.4;
    let mut least = (f64::MAX, 0u32, "");
    for shot in 1..=shots {
        let c = casing::spawn(mech, from, shot, 0.0);
        let Some(early) = casing::at(&c, ground, 0.03) else { continue };
        if early.pos[0] >= from[0] || c.vel[0] >= 0.0 {
            return gate("casings", false, format!("shot {shot}: the casing left toward +x (the weapon's left) {:?}", c.vel));
        }
        for (what, point) in [("eye", face.eye), ("cheek", face.cheek)] {
            let (d, _) = casing::closest(&c, ground, point, 0.5);
            if d < least.0 {
                least = (d, shot, what);
            }
        }
    }
    let ok = least.0 >= face.clearance;
    gate("casings", ok, format!("{shots} casings leave to the right; least distance {:.3} m to the {} (shot {}), clearance {:.3}", least.0, least.2, least.1, face.clearance))
}

/// Every gate on the mechanism and its mesh.
#[must_use]
pub fn all(mech: &Mechanism, doc: &MeshDoc) -> Vec<Gate> {
    all_with(mech, doc, None)
}

/// Every gate, with the magazine the weapon holds (for the port view's follower).
#[must_use]
pub fn all_with(mech: &Mechanism, doc: &MeshDoc, magazine: Option<crate::port::Placed<'_>>) -> Vec<Gate> {
    let (start, events, end) = full_cycle(mech);
    let samples = run(mech, start, &events, end);
    let mut out = vec![
        travel(mech, &samples),
        intersections(mech, doc, &samples),
        lock_open(mech),
        reloads(mech),
        casings(mech, doc, 64),
        crate::port::port_view(mech, doc, magazine),
        crate::port::port_casings(mech, doc, 64),
    ];
    let mut missing: Vec<String> = mech.roles.iter().filter(|r| !doc.bones.iter().any(|b| b.0 == r.bone)).map(|r| r.bone.clone()).collect();
    missing.extend(mech.sockets.iter().filter(|(_, s)| doc.socket(s).is_none()).map(|(p, s)| format!("socket {s} ({p})")));
    let unbound: Vec<String> = mech.roles.iter().flat_map(|r| r.parts.iter().filter(|p| !doc.parts.contains_key(*p)).cloned()).collect();
    missing.extend(unbound.into_iter().map(|p| format!("part {p}")));
    out.push(gate("rig", missing.is_empty(), if missing.is_empty() { format!("{} role bones, {} sockets in the mesh", mech.roles.len(), mech.sockets.len()) } else { format!("missing: {}", missing.join(", ")) }));
    out
}
