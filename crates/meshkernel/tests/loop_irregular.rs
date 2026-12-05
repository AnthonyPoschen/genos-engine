//! A loop through irregular vertices goes on when `max_turn` allows, and a
//! path through waypoints follows them.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn edges(reply: &Result<Value, String>) -> u64 {
    reply
        .as_ref()
        .ok()
        .and_then(|r| r.get("edges"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

/// A 20 x 20 grid with its middle triangulated, so the row through it
/// meets vertices with six and more edges.
fn irregular() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    for c in [
        r#"{"command":"select_mode","mode":"face"}"#,
        r#"{"command":"select","by":"box","min":[-0.31,-1,-0.31],"max":[0.31,1,0.31]}"#,
        r#"{"command":"select_triangulate"}"#,
        r#"{"command":"select_mode","mode":"edge"}"#,
    ] {
        assert!(go(&mut docs, c).is_ok(), "{c}");
    }
    docs
}

#[test]
fn a_loop_stops_at_irregular_vertices_without_max_turn() {
    let mut docs = irregular();
    let reply = go(
        &mut docs,
        r#"{"command":"select","by":"loop","center":[-0.85,0,0.0]}"#,
    );
    assert!(edges(&reply) < 20, "{reply:?}");
}

#[test]
fn a_loop_goes_on_through_irregular_vertices_with_max_turn() {
    let mut docs = irregular();
    let reply = go(
        &mut docs,
        r#"{"command":"select","by":"loop","center":[-0.85,0,0.0],"max_turn":30}"#,
    );
    assert_eq!(edges(&reply), 20, "the whole row: {reply:?}");
}

#[test]
fn a_path_through_points_follows_the_waypoints() {
    let mut docs = irregular();
    let reply = go(
        &mut docs,
        r#"{"command":"select","by":"path","points":[[-1,0,0],[0,0,0.3],[1,0,0]]}"#,
    );
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    let top = reply
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|m| m.get(2))
        .and_then(Value::as_f64);
    assert!(
        top.is_some_and(|z| (z - 0.3).abs() < 0.051),
        "passes the middle waypoint: {reply:?}"
    );
    assert!(edges(&Ok(reply)) >= 20);
}

#[test]
fn a_path_by_vertex_ids_is_accepted() {
    let mut docs = irregular();
    let reply = go(
        &mut docs,
        r#"{"command":"select","by":"path","from":1,"to":6}"#,
    );
    assert!(
        edges(&reply) >= 1,
        "select by path took from and to: {reply:?}"
    );
}

/// A path across a slot pushed into a sphere keeps to the outer surface with
/// `outward` and `corridor`, instead of going down the slot's walls.
#[test]
fn an_outward_path_stays_on_the_surface_facing_like_its_ends() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    // Push a slot into the front so the straight line between the two
    // points crosses an opening's inner walls.
    for c in [
        r#"{"command":"select","by":"box","mode":"vertex","min":[-0.06,-0.05,0.3],"max":[0.06,0.05,0.6]}"#,
        r#"{"command":"select_move","delta":[0,0,-0.25]}"#,
    ] {
        assert!(go(&mut docs, c).is_ok(), "{c}");
    }
    let path = r#"{"command":"select","by":"path","mode":"edge","points":[[-0.2,0,0.45],[0.2,0,0.45]],"outward":true,"corridor":0.15}"#;
    let reply = go(&mut docs, path);
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    let low = reply
        .get("bounds")
        .and_then(|b| b.get("min"))
        .and_then(Value::as_array)
        .and_then(|m| m.get(2))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    assert!(
        low > 0.3,
        "the path goes round the slot, not into it: {reply:?}"
    );
}
