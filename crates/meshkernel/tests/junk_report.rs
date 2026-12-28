#![allow(clippy::panic, reason = "a fixture that cannot be built has nothing to assert")]
//! `junk_report` flags the rim junk a 4 mm ripple averages away: a spike, a
//! sliver and a collapsed face, only inside its scope.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn sheet() -> Mesh {
    primitives::grid(0.02, 0.02, 10, 10).unwrap_or_else(|e| panic!("{e}"))
}

/// The vertex nearest a point on the sheet (x, z).
fn nearest(mesh: &Mesh, x: f64, z: f64) -> u64 {
    mesh.model.vertices.iter().min_by(|a, b| ((a.1[0] - x).hypot(a.1[2] - z)).total_cmp(&(b.1[0] - x).hypot(b.1[2] - z))).map_or(0, |(v, _)| *v)
}

fn report(mesh: Mesh, scope: &str) -> Value {
    let mut docs = Documents::new();
    docs.open("j", mesh).ok();
    let reply = docs.execute("j", "agent", &parse(&format!(r#"[{{"command":"select_mode","mode":"vertex"}},{scope},{{"command":"junk_report"}}]"#)).unwrap_or(Value::Null), None).unwrap_or_else(|e| panic!("{e}"));
    reply.get("reply").unwrap_or(&reply).get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null)
}

fn n(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

const LEFT: &str = r#"{"command":"select","by":"box","min":[-0.011,-1,-0.011],"max":[0.0,1,0.011]}"#;
const RIGHT: &str = r#"{"command":"select","by":"box","min":[0.0005,-1,-0.011],"max":[0.011,1,0.011]}"#;

#[test]
fn a_clean_sheet_reports_clean() {
    let found = report(sheet(), LEFT);
    assert_eq!(found.get("clean").and_then(Value::as_bool), Some(true), "{found:?}");
}

#[test]
fn rim_junk_is_flagged_by_kind_inside_the_scope_only() {
    let mut mesh = sheet();
    // A fold: one vertex pushed 3 mm across its 2 mm neighbour, so the
    // faces between turn over, as a crumpled rim corner does.
    let flipped = nearest(&mesh, -0.006, -0.004);
    if let Some(p) = mesh.model.vertices.get_mut(&flipped) {
        p[0] += 0.003;
        p[1] += 0.0005;
    }
    // A sliver: a vertex slid almost onto its neighbour's edge line.
    let slid = nearest(&mesh, -0.006, 0.004);
    if let Some(p) = mesh.model.vertices.get_mut(&slid) {
        p[0] += 0.0019;
    }
    // A collapsed face: one corner moved onto another.
    let (a, b) = (nearest(&mesh, -0.002, 0.008), nearest(&mesh, 0.0, 0.008));
    let target = mesh.model.vertices[&b];
    mesh.model.vertices.insert(a, target);
    let left = report(mesh.clone(), LEFT);
    assert!(n(&left, "folds") >= 1.0, "{left:?}");
    assert!(n(&left, "slivers") >= 1.0, "{left:?}");
    assert!(n(&left, "degenerate") >= 1.0, "{left:?}");
    let worst: Vec<Value> = left.get("worst").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec);
    assert_eq!(worst.first().and_then(|w| w.get("kind")).and_then(Value::as_str), Some("degenerate"), "worst first: {worst:?}");
    // The junk is all left of x = 0; a scope right of it is clean except the
    // collapsed face, whose corner sits at x = 0.
    let right = report(mesh, r#"{"command":"select","by":"box","min":[0.003,-1,-0.011],"max":[0.011,1,0.011]}"#);
    assert_eq!(right.get("clean").and_then(Value::as_bool), Some(true), "{right:?}");
    let _ = RIGHT;
}

#[test]
fn slivers_by_part_counts_each_thin_quad_once_even_with_no_examples() -> Result<(), String> {
    let mut mesh = primitives::grid(4.0, 0.01, 4, 1)?;
    let faces: Vec<_> = mesh.model.faces.keys().copied().collect();
    mesh.add_part("strip", None, &[], &faces[..3])?;
    mesh.add_part("rim", Some("strip"), &[], &faces[..2])?;
    let mut docs = Documents::new();
    docs.open("j", mesh)?;
    let default = docs.execute("j", "agent", &parse(r#"{"command":"junk_report","all":true}"#)?, None)?;
    let default = default.get("reply").unwrap_or(&default);
    assert_eq!(default.get("slivers").and_then(Value::as_u64), Some(4));
    assert!(default.get("slivers_by_part").is_none());
    let command = parse(r#"{"command":"junk_report","all":true,"by_part":true,"top":0}"#)?;
    let reply = docs.execute("j", "agent", &command, None)?;
    let found = reply.get("reply").unwrap_or(&reply);
    assert_eq!(found.get("slivers").and_then(Value::as_u64), Some(4));
    assert_eq!(found.get("sliver_triangles").and_then(Value::as_u64), Some(8));
    assert!((n(found, "min_angle_deg") - 0.01_f64.atan().to_degrees()).abs() < 1e-6);
    assert_eq!(found.get("worst"), Some(&parse("[]")?));
    let groups = parse(r#"[{"part":"rim","slivers":2},{"part":null,"slivers":1},{"part":"strip","slivers":1}]"#)?;
    assert_eq!(found.get("slivers_by_part"), Some(&groups));
    Ok(())
}

#[test]
fn bad_thresholds_and_no_scope_are_refused() {
    let mut docs = Documents::new();
    docs.open("j", sheet()).ok();
    for (text, says) in [
        (r#"{"command":"junk_report"}"#, "needs a scope"),
        (r#"{"command":"junk_report","all":true,"by_part":"yes"}"#, "by_part must be a boolean"),
        (r#"{"command":"junk_report","all":true,"sliver_deg":90}"#, "sliver_deg is 0 to 60"),
        (r#"{"command":"junk_report","all":true,"fold_deg":200}"#, "fold_deg is 0 to 180"),
    ] {
        let err = docs.execute("j", "agent", &parse(text).unwrap_or(Value::Null), None).err().unwrap_or_default();
        assert!(err.contains(says), "{text}: {err}");
    }
}

/// A sheet folded 130° along x = 0 with half the crease marked intended.
fn creased() -> (Mesh, String) {
    let mut mesh = sheet();
    let turn = 130_f64.to_radians();
    for p in mesh.model.vertices.values_mut() {
        if p[0] > 1e-9 {
            *p = [p[0] * turn.cos(), p[0] * turn.sin(), p[2]];
        }
    }
    let mut line: Vec<(f64, u64)> = mesh.model.vertices.iter().filter(|(_, p)| p[0].abs() < 1e-9 && p[1].abs() < 1e-9).map(|(v, p)| (p[2], *v)).collect();
    line.sort_by(|a, b| a.0.total_cmp(&b.0));
    let marked: Vec<String> = line.windows(2).take(5).map(|w| format!("[{},{}]", w[0].1, w[1].1)).collect();
    (mesh, format!(r#"{{"command":"feature_mark","edges":[{}]}}"#, marked.join(",")))
}

fn creased_report(skip: bool) -> Value {
    let (mesh, mark) = creased();
    let mut docs = Documents::new();
    docs.open("j", mesh).ok();
    let text = format!(r#"[{mark},{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"all"}},{{"command":"junk_report","skip_intended":{skip}}}]"#);
    let reply = docs.execute("j", "agent", &parse(&text).unwrap_or(Value::Null), None).unwrap_or_else(|e| panic!("{e}"));
    reply.get("replies").and_then(Value::as_array).and_then(|r| r.last()).cloned().unwrap_or(Value::Null)
}

#[test]
fn marked_crease_edges_are_skipped_only_when_asked() {
    let all = creased_report(false);
    assert_eq!(n(&all, "folds"), 10.0, "every crease edge is a fold by default: {all:?}");
    assert_eq!(n(&all, "intended_skipped"), 0.0);
    let skipped = creased_report(true);
    assert_eq!(n(&skipped, "folds"), 5.0, "the unmarked half is still flagged: {skipped:?}");
    assert_eq!(n(&skipped, "intended_skipped"), 5.0, "{skipped:?}");
}
