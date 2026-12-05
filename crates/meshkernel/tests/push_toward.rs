#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! `select_push_toward` moves each vertex along its own line to the target,
//! stops at the target's surface plus the offset, fades the push into the
//! surroundings with `proportional`, and refuses bad asks.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::push_toward::PushTarget;
use genos_meshkernel::select::{Falloff, Proportional};
use genos_meshkernel::{primitives, Mesh};

fn len(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// A 0.5-radius sphere with its front cap (z above 0.3) selected.
fn capped() -> Mesh {
    let mut m = primitives::uv_sphere(0.5, 32, 24).unwrap_or_else(|e| panic!("{e}"));
    m.selection.vertices = m
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.3)
        .map(|(v, _)| *v)
        .collect();
    m
}

#[test]
fn a_sphere_target_takes_each_vertex_along_its_own_radius_and_stops_at_the_offset() {
    let mut m = capped();
    let before = m.model.vertices.clone();
    let done = m
        .push_toward(
            &PushTarget::Sphere {
                center: [0.0; 3],
                radius: 0.3,
            },
            1.0,
            0.01,
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(done.moved, m.selection.vertices.len());
    assert_eq!(
        done.reached, done.moved,
        "a distance longer than the gap stops every vertex at the surface"
    );
    for v in &m.selection.vertices {
        let (p, q) = (m.model.vertices[v], before[v]);
        assert!(
            (len(p) - 0.31).abs() < 1e-9,
            "on the sphere plus the offset: {}",
            len(p)
        );
        // Same direction from the centre: it moved along its own radius,
        // not along one world axis.
        let cos = (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]) / (len(p) * len(q));
        assert!(cos > 1.0 - 1e-9, "direction kept, cos {cos}");
    }
    for (v, p) in &m.model.vertices {
        if !m.selection.vertices.contains(v) {
            assert_eq!(
                *p, before[v],
                "unselected vertices stay without proportional"
            );
        }
    }
}

#[test]
fn a_short_distance_moves_that_far_and_never_past_a_point() {
    let mut m = capped();
    let before = m.model.vertices.clone();
    let point = [0.0, 0.0, 0.2];
    let done = m
        .push_toward(&PushTarget::Point(point), 0.05, 0.0, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(done.reached, 0);
    assert!(
        (done.max_move - 0.05).abs() < 1e-9 && (done.mean_move - 0.05).abs() < 1e-9,
        "{done:?}"
    );
    for v in &m.selection.vertices {
        let gap = |p: [f64; 3]| len([p[0] - point[0], p[1] - point[1], p[2] - point[2]]);
        assert!((gap(before[v]) - gap(m.model.vertices[v]) - 0.05).abs() < 1e-9);
    }
    // A long push stops on the point itself, and does not cross it.
    let done = m
        .push_toward(&PushTarget::Point(point), 5.0, 0.0, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(done.reached, done.moved);
    for v in &m.selection.vertices {
        let p = m.model.vertices[v];
        assert!(len([p[0] - point[0], p[1] - point[1], p[2] - point[2]]) < 1e-9);
    }
}

#[test]
fn proportional_fades_the_push_into_the_surroundings() {
    let mut m = capped();
    let before = m.model.vertices.clone();
    let prop = Proportional {
        radius: 0.2,
        falloff: Falloff::Smooth,
        connected: true,
    };
    m.push_toward(&PushTarget::Point([0.0; 3]), 0.05, 0.0, Some(prop))
        .unwrap_or_else(|e| panic!("{e}"));
    let shift = |v: &u64| len([0, 1, 2].map(|k| m.model.vertices[v][k] - before[v][k]));
    let (mut faded, mut far) = (0, 0);
    for v in m
        .model
        .vertices
        .keys()
        .filter(|v| !m.selection.vertices.contains(v))
    {
        let s = shift(v);
        assert!(
            s <= 0.05 + 1e-9,
            "no neighbour moves more than the selection"
        );
        if before[v][2] < 0.3 && before[v][2] > 0.25 {
            faded += usize::from(s > 1e-6 && s < 0.05 - 1e-6);
        }
        if before[v][2] < 0.0 {
            far += usize::from(s > 0.0);
        }
    }
    assert!(
        faded > 0,
        "the ring just outside the cap moves part of the way"
    );
    assert_eq!(far, 0, "the far side, beyond the radius, stays");
}

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("p", "agent", &parse(text).unwrap_or(Value::Null), None)
        .map(|v| v.get("reply").cloned().unwrap_or(v))
}

#[test]
fn a_part_target_closes_a_sheet_onto_a_ball_through_the_command() {
    let mut skin = primitives::grid(0.06, 0.06, 20, 20).unwrap_or_else(|e| panic!("{e}"));
    for p in skin.model.vertices.values_mut() {
        *p = [p[0], p[2], 0.02];
    }
    let ball = primitives::uv_sphere(0.012, 32, 16).unwrap_or_else(|e| panic!("{e}"));
    let old: std::collections::BTreeSet<u64> = skin.model.vertices.keys().copied().collect();
    skin.append(&ball);
    let ids: Vec<u64> = skin
        .model
        .vertices
        .keys()
        .copied()
        .filter(|v| !old.contains(v))
        .collect();
    skin.add_part("ball", None, &ids, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let mut docs = Documents::new();
    docs.open("p", skin).ok();
    let reply = go(
        &mut docs,
        r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.006,-0.006,0.019],"max":[0.006,0.006,0.021]},
        {"command":"select_push_toward","target":{"part":"ball"},"distance":0.05,"offset":0.0005}]"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let last = reply
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|r| r.last())
        .cloned()
        .unwrap_or(Value::Null);
    let moved = last.get("moved").and_then(Value::as_f64).unwrap_or(0.0);
    let reached = last.get("reached").and_then(Value::as_f64).unwrap_or(-1.0);
    assert!(moved > 0.0 && (moved - reached).abs() < 0.5, "{last:?}");
    // Every pushed vertex now sits on the faceted ball plus the offset: no
    // deeper than the sphere through its facet middles, no further out than
    // the sphere through its corners plus the offset.
    let path = common::unique_temp_dir().join(format!("genos-push-{}.json", std::process::id()));
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())
    )
    .is_ok());
    let saved =
        Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default();
    let skin_moved: Vec<f64> = saved
        .model
        .vertices
        .iter()
        .filter(|(v, p)| old.contains(v) && (p[2] - 0.02).abs() > 1e-9)
        .map(|(_, p)| len(*p))
        .collect();
    assert!((f64::from(u32::try_from(skin_moved.len()).unwrap_or(0)) - moved).abs() < 0.5);
    for r in skin_moved {
        assert!(r > 0.0118 && r < 0.0126, "on the ball plus 0.5 mm: {r}");
    }
    for bad in [
        (
            r#"{"command":"select_push_toward","distance":0.01}"#,
            "needs target",
        ),
        (
            r#"{"command":"select_push_toward","target":{"point":[0,0,0]}}"#,
            "needs distance",
        ),
        (
            r#"{"command":"select_push_toward","target":{"part":"nope"},"distance":0.01}"#,
            "nope",
        ),
        (
            r#"{"command":"select_push_toward","target":{"center":[0,0,0],"radius":-1},"distance":0.01}"#,
            "0 or more",
        ),
        (
            r#"{"command":"select_push_toward","target":{"size":1},"distance":0.01}"#,
            "target is",
        ),
    ] {
        let err = go(&mut docs, bad.0).err().unwrap_or_default();
        assert!(err.contains(bad.1), "{} -> {err}", bad.0);
    }
    let none = go(&mut docs, r#"[{"command":"select","by":"none"},{"command":"select_push_toward","target":{"point":[0,0,0]},"distance":0.01}]"#).err().unwrap_or_default();
    assert!(none.contains("nothing is selected"), "{none}");
}

#[test]
fn a_long_push_does_not_flatten_the_neighbours_onto_the_target() {
    let mut m = capped();
    let before = m.model.vertices.clone();
    let prop = Proportional {
        radius: 0.2,
        falloff: Falloff::Smooth,
        connected: true,
    };
    let done = m
        .push_toward(
            &PushTarget::Sphere {
                center: [0.0; 3],
                radius: 0.45,
            },
            10.0,
            0.0,
            Some(prop),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        done.reached,
        m.selection.vertices.len(),
        "the selection lands on the sphere"
    );
    let mut partial = 0;
    for (v, p) in &m.model.vertices {
        if m.selection.vertices.contains(v) {
            assert!((len(*p) - 0.45).abs() < 1e-9);
        } else {
            let shift = len(before[v]) - len(*p);
            assert!(
                (-1e-12..=0.05 + 1e-9).contains(&shift),
                "a neighbour moves at most the rim's 50 mm: {shift}"
            );
            partial += usize::from(shift > 1e-6 && len(*p) > 0.45 + 1e-6);
        }
    }
    assert!(
        partial > 0,
        "neighbours inside the radius are only part way down, not flattened"
    );
}
