#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! `rim_rings` lays even concentric loops round a hole in a sphere: no
//! folds, still one open loop, every vertex on the sphere.

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

const R: f64 = 0.05;

fn holed() -> Mesh {
    let mut mesh = primitives::uv_sphere(R, 48, 24).unwrap_or_else(|e| panic!("{e}"));
    let cap: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            let z: f64 = c.iter().map(|v| mesh.model.vertices[v][2]).sum::<f64>()
                / f64::from(u32::try_from(c.len()).unwrap_or(1));
            z > R * 20f64.to_radians().cos() * 0.98
        })
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = mesh.delete_faces(&cap) {
        panic!("{e}");
    }
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    if let Err(e) = mesh.add_part("skin", None, &all, &[]) {
        panic!("{e}");
    }
    mesh
}

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("h", "agent", &parse(text).unwrap_or(Value::Null), None)
        .map(|v| v.get("reply").cloned().unwrap_or(v))
}

const RIM: &str =
    r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"boundary"}"#;

fn edge_uses(mesh: &Mesh) -> BTreeMap<[u64; 2], u32> {
    let mut uses = BTreeMap::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
        }
    }
    uses
}

#[test]
fn three_even_rings_go_round_a_sphere_hole_without_folds() {
    let mut docs = Documents::new();
    docs.open("h", holed()).ok();
    let rim_before = edge_uses(docs.value("h").unwrap_or_else(|e| panic!("{e}")))
        .values()
        .filter(|n| **n == 1)
        .count();
    let reply = go(
        &mut docs,
        &format!(r#"{RIM},{{"command":"rim_rings","rings":3,"width":0.006}}]"#),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let last = reply
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|r| r.last())
        .cloned()
        .unwrap_or(Value::Null);
    let rim = last.get("rim").and_then(Value::as_f64).unwrap_or(0.0);
    assert!(rim > 10.0, "{last:?}");
    let mesh = docs.value("h").unwrap_or_else(|e| panic!("{e}"));
    let uses = edge_uses(mesh);
    assert!(
        uses.values().all(|n| *n <= 2),
        "every edge has at most two faces"
    );
    assert_eq!(
        uses.values().filter(|n| **n == 1).count(),
        rim_before,
        "still one open loop, the same length"
    );
    for (f, c) in &mesh.model.faces {
        let p: Vec<[f64; 3]> = c.iter().map(|v| mesh.model.vertices[v]).collect();
        let mut n = [0.0; 3];
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let centre = p
            .iter()
            .fold([0.0; 3], |s, q| [s[0] + q[0], s[1] + q[1], s[2] + q[2]]);
        assert!(
            n[0] * centre[0] + n[1] * centre[1] + n[2] * centre[2] > 0.0,
            "face {f} folded"
        );
    }
    for p in mesh.model.vertices.values() {
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!(
            (r - R).abs() < 3e-4,
            "a vertex left the faceted sphere (sag up to 0.25 mm): {r}"
        );
    }
    // Ring spacing: each ring vertex has one neighbour in the next ring
    // out; the steps along those spokes are width / rings = 2 mm.
    let mut links: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for e in uses.keys() {
        links.entry(e[0]).or_default().push(e[1]);
        links.entry(e[1]).or_default().push(e[0]);
    }
    let mut previous: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
    let mut ring: std::collections::BTreeSet<u64> = mesh.selection.vertices.clone();
    for step in 0..3 {
        let mut next = std::collections::BTreeSet::new();
        for v in &ring {
            let out: Vec<u64> = links[v]
                .iter()
                .copied()
                .filter(|n| !ring.contains(n) && !previous.contains(n))
                .collect();
            assert_eq!(
                out.len(),
                1,
                "ring {step} vertex {v} has one spoke out: {out:?}"
            );
            let (p, q) = (mesh.model.vertices[v], mesh.model.vertices[&out[0]]);
            let gap =
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            assert!(
                (gap - 0.002).abs() < 0.0005,
                "uneven ring step {gap} from ring {step}"
            );
            next.insert(out[0]);
        }
        assert_eq!(
            next.len(),
            ring.len(),
            "each ring has as many vertices as the rim"
        );
        previous = ring;
        ring = next;
    }
}

#[test]
fn bad_rings_are_refused_and_change_nothing() {
    let mut docs = Documents::new();
    docs.open("h", holed()).ok();
    for (cmd, says) in [
        (
            r#"{"command":"rim_rings","rings":0,"width":0.006}"#,
            "rings is 1 to 8",
        ),
        (r#"{"command":"rim_rings","rings":3}"#, "needs width"),
        (
            r#"{"command":"rim_rings","rings":3,"width":-1}"#,
            "above zero",
        ),
    ] {
        let err = go(&mut docs, &format!("{RIM},{cmd}]"))
            .err()
            .unwrap_or_default();
        assert!(err.contains(says), "{cmd}: {err}");
    }
    let none = go(&mut docs, r#"[{"command":"select","by":"sphere","center":[0,0,-0.05],"radius":0.01},{"command":"rim_rings","rings":3,"width":0.006}]"#).err().unwrap_or_default();
    assert!(none.contains("open boundary"), "{none}");
    assert_eq!(docs.revision("h"), Ok(1));
}

/// A 60 mm gently domed sheet with a pointed almond hole, 28 by 10 mm:
/// the eye shape whose corners folded the rings.
fn almond() -> Mesh {
    let mut sheet = primitives::grid(0.06, 0.06, 48, 48).unwrap_or_else(|e| panic!("{e}"));
    for p in sheet.model.vertices.values_mut() {
        *p = [p[0], p[2], 0.02 - (p[0] * p[0] + p[2] * p[2]) * 3.0];
    }
    let hole: Vec<u64> = sheet
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            let k = f64::from(u32::try_from(c.len()).unwrap_or(1));
            let (x, y) = c.iter().fold((0.0, 0.0), |(x, y), v| {
                (
                    x + sheet.model.vertices[v][0] / k,
                    y + sheet.model.vertices[v][1] / k,
                )
            });
            let t = x / 0.014;
            t.abs() < 1.0 && y.abs() < 0.005 * (1.0 - t * t)
        })
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = sheet.delete_faces(&hole) {
        panic!("{e}");
    }
    // Lay the stair-stepped rim on the almond curve itself, as an outline
    // patch leaves it: each rim vertex slides along its line from the
    // centre onto the outline, so the hole has two sharp points.
    let mut uses: BTreeMap<[u64; 2], u32> = BTreeMap::new();
    for c in sheet.model.faces.values() {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
        }
    }
    let rim: std::collections::BTreeSet<u64> = uses
        .iter()
        .filter(|(_, n)| **n == 1)
        .flat_map(|(e, _)| *e)
        .collect();
    for v in rim {
        let p = sheet.model.vertices[&v];
        if p[0].abs() > 0.025 || p[1].abs() > 0.025 {
            continue;
        }
        // Bisect for the scale k where (k x, k y) is on the outline.
        let inside = |k: f64| {
            let t = k * p[0] / 0.014;
            t.abs() < 1.0 && (k * p[1]).abs() < 0.005 * (1.0 - t * t)
        };
        let (mut lo, mut hi) = (0.0, 4.0);
        for _ in 0..50 {
            let mid = f64::midpoint(lo, hi);
            if inside(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (x, y) = (lo * p[0], lo * p[1]);
        sheet
            .model
            .vertices
            .insert(v, [x, y, 0.02 - (x * x + y * y) * 3.0]);
    }
    sheet
}

#[test]
fn a_pointed_hole_is_refused_rather_than_folded() {
    // Before the guard, 3 rings 4 mm wide round this almond folded 20
    // faces at its two tips (about 70° corners).
    let mut docs = Documents::new();
    docs.open("h", almond()).ok();
    let err = go(
        &mut docs,
        r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"boundary"},{"command":"select","by":"sphere","center":[0,0,0.02],"radius":0.02,"op":"intersect"},{"command":"rim_rings","rings":3,"width":0.004}]"#,
    )
    .err()
    .unwrap_or_default();
    assert!(
        err.contains("refuses a pointed rim") && err.contains("outline_patch"),
        "{err}"
    );
    assert_eq!(docs.revision("h"), Ok(1), "nothing changed");
}
