//! Gates on what the eye sees through the ejection port, and on the casings
//! that leave it past the open dust cover. They pose the mesh by the
//! mechanism (each part by the role of the part or of its nearest ancestor)
//! and cast rays from the weapon's right side through the port socket.

use crate::casing;
use crate::doc::MeshDoc;
use crate::gates::Gate;
use crate::mechanism::{Mechanism, Role};
use crate::motion::{self, Rigid};

/// A sight ray reaches at least this far past the port socket (x) through
/// the empty receiver with the bolt locked back: across the bolt channel,
/// not into a wall behind the port.
pub const EMPTY_DEPTH: f64 = 0.015;
/// The rays to the chamber and the follower start this far above the port
/// socket: the eye looks down and forward into the port, over its sill.
pub const EYE_RISE: f64 = 0.006;
/// The part that holds the chamber.
pub const CHAMBER_PART: &str = "barrel_extension";

/// A magazine document and where its origin sits in the weapon frame.
pub type Placed<'a> = (&'a MeshDoc, [f64; 3]);

struct Tri {
    t: [[f64; 3]; 3],
    /// The part's top ancestor (its family), prefixed `magazine:` for the magazine.
    family: String,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    if n > 0.0 { scale(a, 1.0 / n) } else { a }
}

/// Distance along the ray to the triangle, either side facing.
#[expect(clippy::many_single_char_names, reason = "vector algebra in its usual letters")]
fn ray_hit(o: [f64; 3], d: [f64; 3], t: &[[f64; 3]; 3]) -> Option<f64> {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(d, e2);
    let a = dot(e1, p);
    if a.abs() < 1e-15 {
        return None;
    }
    let f = 1.0 / a;
    let s = sub(o, t[0]);
    let u = f * dot(s, p);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let dist = f * dot(e2, q);
    (dist > 1e-9).then_some(dist)
}

/// The closest point of triangle `t` to `p` (Ericson, Real-Time Collision Detection 5.1.5).
#[expect(clippy::many_single_char_names, reason = "the textbook's letters")]
fn closest_on_tri(p: [f64; 3], t: &[[f64; 3]; 3]) -> [f64; 3] {
    let (a, b, c) = (t[0], t[1], t[2]);
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// The top ancestor of `part`.
fn family(doc: &MeshDoc, part: &str) -> String {
    let mut name = part.to_owned();
    for _ in 0..32 {
        match doc.parts.get(&name).and_then(|(parent, _)| parent.clone()) {
            Some(p) => name = p,
            None => break,
        }
    }
    name
}

/// The transform of `part` at `values`: the role that lists it or its nearest listed ancestor.
fn rigid_of(mech: &Mechanism, doc: &MeshDoc, values: &[(Role, f64)], part: &str) -> Rigid {
    let mut name = Some(part.to_owned());
    for _ in 0..32 {
        let Some(n) = name else { break };
        if let Some(rig) = mech.roles.iter().find(|r| r.parts.contains(&n)) {
            let v = values.iter().find(|(r, _)| *r == rig.role).map_or(rig.rest, |(_, v)| *v);
            return motion::rig_transform(rig, v);
        }
        name = doc.parts.get(&n).and_then(|(parent, _)| parent.clone());
    }
    Rigid::IDENTITY
}

/// Every triangle of the weapon posed at `values`, and of the magazine.
fn scene(mech: &Mechanism, doc: &MeshDoc, values: &[(Role, f64)], magazine: Option<Placed<'_>>) -> Vec<Tri> {
    let mut out = Vec::new();
    for (name, (_, own)) in &doc.parts {
        let r = rigid_of(mech, doc, values, name);
        let fam = family(doc, name);
        for t in doc.triangles(own) {
            out.push(Tri { t: [r.apply(t[0]), r.apply(t[1]), r.apply(t[2])], family: fam.clone() });
        }
    }
    if let Some((mag, at)) = magazine {
        let mag_on = mech.rig(Role::Magazine).map_or(Rigid::IDENTITY, |rig| {
            let v = values.iter().find(|(r, _)| *r == Role::Magazine).map_or(rig.rest, |(_, v)| *v);
            motion::rig_transform(rig, v)
        });
        for (name, (_, own)) in &mag.parts {
            let fam = format!("magazine:{}", family(mag, name));
            for t in mag.triangles(own) {
                let p = |q: [f64; 3]| mag_on.apply(add(q, at));
                out.push(Tri { t: [p(t[0]), p(t[1]), p(t[2])], family: fam.clone() });
            }
        }
    }
    out
}

fn first(scene: &[Tri], o: [f64; 3], d: [f64; 3]) -> Option<(f64, &str)> {
    scene.iter().filter_map(|t| ray_hit(o, d, &t.t).map(|h| (h, t.family.as_str()))).min_by(|a, b| a.0.total_cmp(&b.0))
}

fn values_with(mech: &Mechanism, set: &[(Role, f64)]) -> Vec<(Role, f64)> {
    mech.roles
        .iter()
        .map(|r| (r.role, set.iter().find(|(role, _)| *role == r.role).map_or(r.rest, |(_, v)| *v)))
        .collect()
}

/// The centre of the part family `name`'s triangles' bounds at `values`, with z at their least (the rear face).
fn rear_centre(scene: &[Tri], name: &str) -> Option<[f64; 3]> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for t in scene.iter().filter(|t| t.family == name) {
        for p in &t.t {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo[0] <= hi[0]).then_some([f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1]), lo[2] + 0.0003])
}

/// The top centre of the family `name`'s triangles.
fn top_centre(scene: &[Tri], name: &str) -> Option<[f64; 3]> {
    let pts: Vec<[f64; 3]> = scene.iter().filter(|t| t.family == name).flat_map(|t| t.t).collect();
    let top = pts.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let near: Vec<&[f64; 3]> = pts.iter().filter(|p| p[1] > top - 0.0005).collect();
    if near.is_empty() {
        return None;
    }
    let n = f64::from(u32::try_from(near.len()).unwrap_or(u32::MAX));
    let sum = near.iter().fold([0.0; 3], |s, p| add(s, **p));
    Some([sum[0] / n, top - 0.0002, sum[2] / n])
}

fn port_at(mech: &Mechanism, doc: &MeshDoc) -> Option<[f64; 3]> {
    Some(doc.socket(&mech.ejection.socket)?.position)
}

/// What the eye sees through the port from the right side (-x), in three
/// states: at rest the cover; bolt forward with the cover open the bolt
/// carrier group; bolt locked back on an empty magazine the empty receiver
/// (a ray through the port centre reaches [`EMPTY_DEPTH`] past the port),
/// the chamber (a ray to the [`CHAMBER_PART`]'s rear face hits it) and, with
/// a magazine, its follower (a ray from over the port to the follower's top
/// hits the magazine). A weapon with no cover (an AK-pattern rifle) sees the
/// bolt carrier group at rest, and with no hold-open the bolt is held back
/// at its full travel (by the hand). A weapon with no cycled part is not
/// checked.
#[expect(clippy::many_single_char_names, reason = "vector algebra in its usual letters")]
#[must_use]
pub fn port_view(mech: &Mechanism, doc: &MeshDoc, magazine: Option<Placed<'_>>) -> Gate {
    let name = "port_view";
    let Some(cyc) = mech.rig(mech.cycles) else {
        return Gate { name: name.into(), ok: true, detail: "n/a: no cycled part".into() };
    };
    let cover = mech.rig(Role::EjectionPortCover);
    let Some(p) = port_at(mech, doc) else {
        return Gate { name: name.into(), ok: false, detail: format!("no socket {}", mech.ejection.socket) };
    };
    let bcg = cyc.parts.iter().map(|q| family(doc, q)).collect::<Vec<_>>();
    let right = [1.0, 0.0, 0.0];
    let from = |q: [f64; 3]| [q[0] - 0.05, q[1], q[2]];
    let mut fails = Vec::new();
    let mut notes = Vec::new();
    let opened: Vec<(Role, f64)> = cover.map(|c| (Role::EjectionPortCover, motion::full(c))).into_iter().collect();
    let rest = scene(mech, doc, &values_with(mech, &[]), magazine);
    if let Some(cover) = cover {
        // At rest: the cover; then bolt forward, cover open: the bolt carrier group.
        let cover_family = family(doc, cover.parts.first().map_or("", String::as_str));
        match first(&rest, from(p), right) {
            Some((_, f)) if f == cover_family => notes.push("rest: cover".to_owned()),
            other => fails.push(format!("rest: sees {:?}, not the cover", other.map(|h| h.1))),
        }
        let fwd = scene(mech, doc, &values_with(mech, &opened), magazine);
        match first(&fwd, from(p), right) {
            Some((h, f)) if bcg.iter().any(|b| b == f) => notes.push(format!("forward: {f} at {:.1} mm", (h - 0.05) * 1e3)),
            other => fails.push(format!("forward: sees {:?}, not the bolt carrier group", other.map(|h| h.1))),
        }
    } else {
        // No cover (an AK's port is always open): at rest the bolt carrier group closes it.
        match first(&rest, from(p), right) {
            Some((h, f)) if bcg.iter().any(|b| b == f) => notes.push(format!("rest: {f} at {:.1} mm", (h - 0.05) * 1e3)),
            other => fails.push(format!("rest: sees {:?}, not the bolt carrier group", other.map(|h| h.1))),
        }
    }
    // Back on an empty magazine: held open by the catch, or (no hold-open)
    // held at full travel by the hand.
    let back = if mech.hold_open { mech.lock_value } else { motion::full(cyc) };
    let mut held = opened.clone();
    held.push((mech.cycles, back));
    held.push((Role::BoltCatch, mech.rig(Role::BoltCatch).map_or(0.0, motion::full)));
    let locked = scene(mech, doc, &values_with(mech, &held), magazine);
    match first(&locked, from(p), right) {
        Some((h, f)) if h - 0.05 >= EMPTY_DEPTH => notes.push(format!("locked: {f} at {:.1} mm", (h - 0.05) * 1e3)),
        Some((h, f)) => fails.push(format!("locked: {f} at {:.1} mm (need >= {:.0})", (h - 0.05) * 1e3, EMPTY_DEPTH * 1e3)),
        None => fails.push("locked: the ray leaves through the weapon".into()),
    }
    let eye = [p[0], p[1] + EYE_RISE, p[2]];
    match rear_centre(&locked, CHAMBER_PART) {
        None => fails.push(format!("no part {CHAMBER_PART}")),
        Some(c) => {
            let d = unit(sub(c, eye));
            match first(&locked, sub(eye, scale(d, 0.05)), d) {
                Some((h, f)) if f == CHAMBER_PART => notes.push(format!("chamber at {:.1} mm", (h - 0.05) * 1e3)),
                other => fails.push(format!("chamber: sees {:?}", other.map(|x| x.1))),
            }
        }
    }
    if let Some((mag, _)) = magazine {
        let follower = mag.parts.keys().find(|k| k.contains("follower")).map(|k| format!("magazine:{}", family(mag, k)));
        match follower.as_deref().and_then(|f| top_centre(&locked, f).map(|c| (f, c))) {
            None => fails.push("the magazine has no follower part".into()),
            Some((fname, c)) => {
                let d = unit(sub(c, eye));
                match first(&locked, sub(eye, scale(d, 0.05)), d) {
                    Some((h, f)) if f == fname => notes.push(format!("follower at {:.1} mm", (h - 0.05) * 1e3)),
                    other => fails.push(format!("follower: sees {:?}", other.map(|x| x.1))),
                }
            }
        }
    }
    let ok = fails.is_empty();
    Gate { name: name.into(), ok, detail: if ok { notes.join("; ") } else { fails.join("; ") } }
}

/// The casings of `shots` shots leave the port without touching the open
/// cover: over their first 50 ms each casing's centre stays its radius
/// clear of the cover's triangles.
#[expect(clippy::many_single_char_names, reason = "vector algebra in its usual letters")]
#[must_use]
pub fn port_casings(mech: &Mechanism, doc: &MeshDoc, shots: u32) -> Gate {
    let name = "port_casings";
    let Some(cover) = mech.rig(Role::EjectionPortCover) else {
        return Gate { name: name.into(), ok: true, detail: "n/a: no ejection port cover".into() };
    };
    let Some(p) = port_at(mech, doc) else {
        return Gate { name: name.into(), ok: false, detail: format!("no socket {}", mech.ejection.socket) };
    };
    let r = motion::rig_transform(cover, motion::full(cover));
    let tris: Vec<[[f64; 3]; 3]> = cover.parts.iter().flat_map(|q| doc.triangles(&doc.part_vertices(q))).map(|t| [r.apply(t[0]), r.apply(t[1]), r.apply(t[2])]).collect();
    if tris.is_empty() {
        return Gate { name: name.into(), ok: false, detail: "the cover has no triangles".into() };
    }
    let radius = mech.ejection.radius;
    let mut least = (f64::MAX, 0u32);
    for shot in 1..=shots {
        let c = casing::spawn(mech, p, shot, 0.0);
        let mut t = 0.0;
        while t <= 0.05 {
            if let Some(at) = casing::at(&c, -1.4, t) {
                for tri in &tris {
                    let q = closest_on_tri(at.pos, tri);
                    let d = dot(sub(q, at.pos), sub(q, at.pos)).sqrt();
                    if d < least.0 {
                        least = (d, shot);
                    }
                }
            }
            t += 0.0005;
        }
    }
    let ok = least.0 >= radius;
    Gate { name: name.into(), ok, detail: format!("{shots} casings; least distance {:.1} mm from the open cover (shot {}), casing radius {:.1}", least.0 * 1e3, least.1, radius * 1e3) }
}
