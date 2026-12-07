//! Deterministic tests for P3.2 (Laplacian bone heat), P3.3 (`smooth_weights` & `lock_part_bone`),
//! P3.4 (`humanoid_twist_bones`), and P3.5 (`add_corrective_shape` & save/load).

mod common;

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshcheck::model::CorrectiveShape;
use genos_meshcheck::skin;
use genos_meshkernel::document::Documents;
use genos_meshkernel::skin::{WeightMethod, MAX_INFLUENCES};
use genos_meshkernel::{primitives, Key, Mesh, Track};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn frac(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(0))
}

fn add_cylinder_shell(
    mesh: &mut Mesh,
    center_x: f64,
    y_min: f64,
    y_max: f64,
    radius: f64,
    segments: usize,
    rings_n: usize,
) -> Vec<u64> {
    let mut rings = Vec::with_capacity(rings_n);
    let mut all = Vec::new();
    for r in 0..rings_n {
        let t = frac(r) / frac(rings_n - 1);
        let y = y_min + (y_max - y_min) * t;
        let mut ring = Vec::with_capacity(segments);
        for i in 0..segments {
            let a = std::f64::consts::TAU * frac(i) / frac(segments);
            let id = mesh.add_vertex([center_x + radius * a.cos(), y, radius * a.sin()]);
            ring.push(id);
            all.push(id);
        }
        rings.push(ring);
    }
    for r in 0..rings_n - 1 {
        for i in 0..segments {
            let j = (i + 1) % segments;
            let _ = mesh.add_face(vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]]);
        }
    }
    let _ = mesh.add_face(rings[rings_n - 1].iter().rev().copied().collect());
    let _ = mesh.add_face(rings[0].clone());
    all
}

fn weight_of(mesh: &Mesh, vid: u64, bone: &str) -> f64 {
    mesh.model
        .weights
        .get(&vid)
        .and_then(|list| list.iter().find(|i| i.bone == bone))
        .map_or(0.0, |i| i.weight)
}

#[test]
fn bone_heat_isolates_two_parallel_fingers_five_mm_apart_with_zero_bleed() {
    let mut mesh = Mesh::new();
    // Two cylinders of radius 8 mm, 80 mm long, separated by a 5 mm air gap (centers 21 mm apart).
    let radius = 0.008;
    let gap = 0.005;
    let cx = radius + gap * 0.5;
    let finger_a = add_cylinder_shell(&mut mesh, -cx, 0.0, 0.08, radius, 12, 9);
    let finger_b = add_cylinder_shell(&mut mesh, cx, 0.0, 0.08, radius, 12, 9);
    assert!(mesh.add_bone("finger_a", None, [-cx, 0.005, 0.0], Some([-cx, 0.075, 0.0])).is_ok());
    assert!(mesh.add_bone("finger_b", None, [cx, 0.005, 0.0], Some([cx, 0.075, 0.0])).is_ok());

    let weighted = mesh.auto_weights(&[], 2).unwrap_or(0);
    assert_eq!(weighted, finger_a.len() + finger_b.len());

    for &v in &finger_a {
        let wa = weight_of(&mesh, v, "finger_a");
        let wb = weight_of(&mesh, v, "finger_b");
        assert!(wa > 0.99, "Finger A vertex {v} should have >99% on finger_a, got {wa}");
        assert!(wb < 1e-12, "Finger A vertex {v} must have 0% bleed to finger_b, got {wb}");
    }
    for &v in &finger_b {
        let wa = weight_of(&mesh, v, "finger_a");
        let wb = weight_of(&mesh, v, "finger_b");
        assert!(wb > 0.99, "Finger B vertex {v} should have >99% on finger_b, got {wb}");
        assert!(wa < 1e-12, "Finger B vertex {v} must have 0% bleed to finger_a, got {wa}");
    }

    // Confirm legacy distance mode still works and exhibits cross-finger bleed across the 5 mm gap.
    assert!(mesh.auto_weights_with(&[], 2, WeightMethod::Distance).is_ok());
    let max_bleed = finger_a
        .iter()
        .map(|&v| weight_of(&mesh, v, "finger_b"))
        .fold(0.0_f64, f64::max);
    assert!(
        max_bleed > 0.15,
        "Euclidean distance weights should bleed across 5mm gap, got max {max_bleed}"
    );
}

#[test]
fn bone_heat_isolates_connected_fingers_joined_at_a_palm() {
    let mut mesh = Mesh::new();
    // Single connected component: two parallel finger tubes (radius 8 mm, 5 mm air gap, 80 mm long)
    // connected by a bottom palm bridge at y = 0.
    let radius = 0.008;
    let gap = 0.005;
    let cx = radius + gap * 0.5;
    let segs = 8_usize;
    let rings_n = 11_usize;
    let build_open_finger = |m: &mut Mesh, center_x: f64| -> Vec<Vec<u64>> {
        let mut rings = Vec::with_capacity(rings_n);
        for r in 0..rings_n {
            let y = 0.08 * frac(r) / frac(rings_n - 1);
            let mut ring = Vec::with_capacity(segs);
            for i in 0..segs {
                let a = std::f64::consts::TAU * frac(i) / frac(segs);
                ring.push(m.add_vertex([center_x + radius * a.cos(), y, radius * a.sin()]));
            }
            rings.push(ring);
        }
        for r in 0..rings_n - 1 {
            for i in 0..segs {
                let j = (i + 1) % segs;
                let _ = m.add_face(vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]]);
            }
        }
        let _ = m.add_face(rings[rings_n - 1].iter().rev().copied().collect());
        rings
    };
    let rings_a = build_open_finger(&mut mesh, -cx);
    let rings_b = build_open_finger(&mut mesh, cx);
    // Bridge the bases at y = 0 so both fingers belong to ONE connected component.
    let _ = mesh.add_face(vec![rings_a[0][0], rings_b[0][4], rings_b[0][5], rings_a[0][7]]);
    let _ = mesh.add_face(vec![rings_a[0][0], rings_a[0][1], rings_b[0][3], rings_b[0][4]]);

    assert!(mesh.add_bone("palm", None, [0.0, -0.02, 0.0], Some([0.0, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("finger_a", Some("palm"), [-cx, 0.004, 0.0], Some([-cx, 0.076, 0.0])).is_ok());
    assert!(mesh.add_bone("finger_b", Some("palm"), [cx, 0.004, 0.0], Some([cx, 0.076, 0.0])).is_ok());

    assert!(mesh.auto_weights(&[], 4).is_ok());

    // Mid-to-tip rings of Finger A must stay >99% on finger_a with <1% bleed from finger_b.
    for ring in &rings_a[5..] {
        for &v in ring {
            let wa = weight_of(&mesh, v, "finger_a");
            let wb = weight_of(&mesh, v, "finger_b");
            assert!(wa > 0.99, "connected Finger A vertex {v} weight on finger_a = {wa}");
            assert!(wb < 0.01, "connected Finger A vertex {v} bleed to finger_b = {wb}");
        }
    }
}

#[test]
fn bone_heat_falls_back_cleanly_on_disconnected_shell_without_visible_bones() {
    let mut mesh = Mesh::new();
    let inner = add_cylinder_shell(&mut mesh, 0.0, 0.0, 1.0, 0.2, 8, 4);
    let floating = add_cylinder_shell(&mut mesh, 3.0, 0.0, 1.0, 0.2, 8, 4);
    assert!(mesh.add_bone("core", None, [0.0, 0.1, 0.0], Some([0.0, 0.9, 0.0])).is_ok());

    assert!(mesh.auto_weights(&[], 2).is_ok());
    for &v in inner.iter().chain(&floating) {
        let sum: f64 = mesh
            .model
            .weights
            .get(&v)
            .map_or(0.0, |l| l.iter().map(|i| i.weight).sum());
        assert!((sum - 1.0).abs() < 1e-6, "vertex {v} sum {sum}");
    }
}

#[test]
fn smooth_weights_and_lock_part_bone_work_via_api_and_mcp() {
    let mut docs = Documents::new();
    let mut mesh = Mesh::new();
    let segs = 8_usize;
    let mut rings = Vec::new();
    for r in 0..5 {
        let y = frac(r) * 0.25;
        let mut ring = Vec::new();
        for i in 0..segs {
            let a = std::f64::consts::TAU * frac(i) / frac(segs);
            ring.push(mesh.add_vertex([0.1 * a.cos(), y, 0.1 * a.sin()]));
        }
        rings.push(ring);
    }
    for r in 0..4 {
        for i in 0..segs {
            let j = (i + 1) % segs;
            let _ = mesh.add_face(vec![rings[r][i], rings[r + 1][i], rings[r + 1][j], rings[r][j]]);
        }
    }
    let _ = mesh.add_bone("lower", None, [0.0, 0.0, 0.0], Some([0.0, 0.5, 0.0]));
    let _ = mesh.add_bone("upper", Some("lower"), [0.0, 0.5, 0.0], Some([0.0, 1.0, 0.0]));
    let _ = mesh.set_weights(&rings[0], &[("lower".into(), 1.0)]);
    let _ = mesh.set_weights(&rings[1], &[("lower".into(), 1.0)]);
    let _ = mesh.set_weights(&rings[2], &[("upper".into(), 1.0)]);
    let _ = mesh.set_weights(&rings[3], &[("upper".into(), 1.0)]);
    let _ = mesh.set_weights(&rings[4], &[("upper".into(), 1.0)]);
    let _ = mesh.add_part("vest", None, &rings[3], &[]);
    let _ = mesh.add_part("pouch", Some("vest"), &rings[4], &[]);

    assert!(docs.open("char", mesh).is_ok());

    // Smooth along mesh edges via MCP command.
    let res = docs.execute(
        "char",
        "agent",
        &json(r#"{"command":"smooth_weights","steps":2,"strength":0.6}"#),
        None,
    );
    assert!(res.is_ok(), "{res:?}");
    let after_smooth = docs.value("char").cloned().unwrap_or_default();
    let v_mid = rings[2][0];
    let w_lower = weight_of(&after_smooth, v_mid, "lower");
    let w_upper = weight_of(&after_smooth, v_mid, "upper");
    assert!(
        w_lower > 0.05 && w_upper > 0.05 && w_upper < 0.95,
        "smoothing should blend across the sharp joint boundary: lower={w_lower} upper={w_upper}"
    );
    for list in after_smooth.model.weights.values() {
        assert!(list.len() <= MAX_INFLUENCES);
        let sum: f64 = list.iter().map(|i| i.weight).sum();
        assert!((sum - 1.0).abs() < 1e-6);
    }

    // Lock only "vest" (descendants: false) -> pouch keeps its smoothed weights.
    let lock_parent = docs.execute(
        "char",
        "agent",
        &json(r#"{"command":"lock_part_bone","part":"vest","bone":"lower","descendants":false}"#),
        None,
    );
    assert!(lock_parent.is_ok(), "{lock_parent:?}");
    let after_parent_lock = docs.value("char").cloned().unwrap_or_default();
    for &v in &rings[3] {
        assert!((weight_of(&after_parent_lock, v, "lower") - 1.0).abs() < 1e-12);
    }
    for &v in &rings[4] {
        assert!(weight_of(&after_parent_lock, v, "upper") > 0.5);
    }

    // Lock "vest" with descendants: true -> pouch is also locked 100% to "lower".
    let lock_all = docs.execute(
        "char",
        "agent",
        &json(r#"{"command":"lock_part_bone","part":"vest","bone":"lower","descendants":true}"#),
        None,
    );
    assert!(lock_all.is_ok(), "{lock_all:?}");
    let after_all_lock = docs.value("char").cloned().unwrap_or_default();
    for &v in rings[3].iter().chain(&rings[4]) {
        let list = &after_all_lock.model.weights[&v];
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].bone, "lower");
        assert!((list[0].weight - 1.0).abs() < 1e-12);
    }
}

#[test]
fn humanoid_twist_bones_inserts_clavicles_and_arm_twists_symmetrically() {
    let mut docs = Documents::new();
    let mut mesh = primitives::cuboid([1.2, 1.8, 0.4]).unwrap_or_default();
    let _ = mesh.add_bone("pelvis", None, [0.0, 0.0, 0.0], Some([0.0, 0.2, 0.0]));
    let _ = mesh.add_bone("chest", Some("pelvis"), [0.0, 0.2, 0.0], Some([0.0, 0.55, 0.0]));
    let _ = mesh.add_bone("upper_arm_l", Some("chest"), [0.2, 0.5, 0.0], Some([0.45, 0.5, 0.0]));
    let _ = mesh.add_bone("forearm_l", Some("upper_arm_l"), [0.45, 0.5, 0.0], Some([0.7, 0.5, 0.0]));
    let _ = mesh.add_bone("upper_arm_r", Some("chest"), [-0.2, 0.5, 0.0], Some([-0.45, 0.5, 0.0]));
    let _ = mesh.add_bone("forearm_r", Some("upper_arm_r"), [-0.45, 0.5, 0.0], Some([-0.7, 0.5, 0.0]));
    assert!(docs.open("rig", mesh).is_ok());

    let reply = docs
        .execute("rig", "agent", &json(r#"{"command":"add_twist_bones"}"#), None)
        .unwrap_or(Value::Null);
    let added = reply
        .get("added")
        .and_then(Value::as_array)
        .map_or(0, <[Value]>::len);
    assert_eq!(added, 6, "expected 6 inserted bones, got {reply:?}");

    let updated = docs.value("rig").cloned().unwrap_or_default();
    for expected in [
        "clavicle_l",
        "clavicle_r",
        "upper_arm_twist_l",
        "upper_arm_twist_r",
        "forearm_twist_l",
        "forearm_twist_r",
    ] {
        assert!(
            updated.model.bones.iter().any(|b| b.name == expected),
            "missing bone {expected}"
        );
    }
    let ua_l = updated.model.bones.iter().find(|b| b.name == "upper_arm_l");
    assert_eq!(ua_l.and_then(|b| b.parent.as_deref()), Some("clavicle_l"));
    let ua_r = updated.model.bones.iter().find(|b| b.name == "upper_arm_r");
    assert_eq!(ua_r.and_then(|b| b.parent.as_deref()), Some("clavicle_r"));

    let check = skin::check(&updated.model);
    assert!(
        check.mirror_error.as_ref().is_none_or(|(err, _, _)| *err < 1e-9),
        "twist bones must preserve exact symmetry: {:?}",
        check.mirror_error
    );

    // Calling again is idempotent.
    let repeat = docs
        .execute("rig", "agent", &json(r#"{"command":"add_twist_bones"}"#), None)
        .unwrap_or(Value::Null);
    let added_again = repeat
        .get("added")
        .and_then(Value::as_array)
        .map_or(99, <[Value]>::len);
    assert_eq!(added_again, 0);
}

#[test]
fn corrective_shape_mcp_command_clips_undo_and_save_roundtrip() {
    let mut docs = Documents::new();
    let mut mesh = primitives::cuboid([1.0, 2.0, 1.0]).unwrap_or_default();
    let _ = mesh.add_bone("hip", None, [0.0, -1.0, 0.0], Some([0.0, 0.0, 0.0]));
    let _ = mesh.add_bone("spine", Some("hip"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]));
    let _ = mesh.auto_weights(&[], 2);
    let _ = mesh.set_clip(
        "bend",
        1.0,
        vec![Track {
            bone: "spine".into(),
            keys: vec![
                Key {
                    time: 0.0,
                    rotation: [0.0, 0.0, 0.0],
                },
                Key {
                    time: 1.0,
                    rotation: [0.0, 0.0, 90.0],
                },
            ],
        }],
    );
    let target_v = *mesh.model.vertices.keys().next().unwrap_or(&1);
    let base_rest = mesh.sample_clip("bend", 0.0, false).unwrap_or_default().vertices[&target_v];
    let base_full = mesh.sample_clip("bend", 1.0, false).unwrap_or_default().vertices[&target_v];
    assert!(docs.open("box", mesh).is_ok());

    let cmd = format!(
        r#"{{"command":"add_corrective_shape","name":"bend_fix","bone":"spine","axis":"z","trigger_deg":90,"falloff_deg":45,"deltas":{{"{target_v}":[0.0,0.25,0.0]}}}}"#
    );
    let reply = docs.execute("box", "agent", &json(&cmd), None);
    assert!(reply.is_ok(), "{reply:?}");

    let with_corr = docs.value("box").cloned().unwrap_or_default();
    let corr_rest = with_corr.sample_clip("bend", 0.0, false).unwrap_or_default().vertices[&target_v];
    let corr_full = with_corr.sample_clip("bend", 1.0, false).unwrap_or_default().vertices[&target_v];
    for k in 0..3 {
        assert!((corr_rest[k] - base_rest[k]).abs() < 1e-12);
    }
    assert!(((corr_full[1] - base_full[1]) - 0.25).abs() < 1e-9);

    // Save and load round-trip via unique_temp_dir.
    let dir = common::unique_temp_dir();
    let path = dir.join("box.json");
    let save_cmd = format!(r#"{{"command":"save","path":"{}"}}"#, path.display());
    let save_res = docs.execute("box", "agent", &json(&save_cmd), None);
    assert!(save_res.is_ok(), "{save_res:?}");
    let loaded_text = std::fs::read_to_string(&path).unwrap_or_default();
    let loaded = Mesh::load_text(&loaded_text).unwrap_or_default();
    assert_eq!(loaded.model.correctives.len(), 1);
    assert_eq!(loaded.model.correctives[0].name, "bend_fix");
    let loaded_full = loaded.sample_clip("bend", 1.0, false).unwrap_or_default().vertices[&target_v];
    assert!(((loaded_full[1] - base_full[1]) - 0.25).abs() < 1e-9);

    // Undo removes the corrective shape cleanly.
    assert!(docs.undo("box", "agent").is_ok());
    let undone = docs.value("box").cloned().unwrap_or_default();
    assert_eq!(undone.model.correctives.len(), 0);

    // Direct Rust API validation check.
    let mut direct = loaded;
    assert!(direct
        .add_corrective_shape(CorrectiveShape {
            name: "bad".into(),
            bone: "missing".into(),
            axis: [0.0, 0.0, 1.0],
            trigger_deg: 90.0,
            falloff_deg: 30.0,
            deltas: BTreeMap::new(),
        })
        .is_err());
}
