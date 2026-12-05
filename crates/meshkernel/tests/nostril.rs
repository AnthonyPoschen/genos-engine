//! A nostril cut into an underside stays closed, rings its hole and goes in
//! as deep as asked; on a surface facing the wrong way it is refused.

mod common;

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("n", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn saved(docs: &mut Documents) -> Mesh {
    // One file per thread: the tests run in parallel.
    let path = common::unique_temp_dir().join(format!(
        "genos-nostril-{}-{:?}.json",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = go(
        docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()),
    );
    Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default()
}

fn closed_and_outward(mesh: &Mesh) -> bool {
    let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
    let mut directed = std::collections::BTreeSet::new();
    for c in mesh.model.faces.values() {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            if !directed.insert((a, b)) {
                return false;
            }
        }
    }
    uses.values().all(|n| *n == 2)
}

#[test]
fn a_nostril_goes_in_as_deep_as_asked_and_the_surface_stays_closed() {
    let mut docs = Documents::new();
    docs.open("n", primitives::uv_sphere(0.1, 64, 48).unwrap_or_default())
        .ok();
    let before = saved(&mut docs);
    let reply = go(
        &mut docs,
        r#"{"command":"nostril_cut","center":[0,-0.1,0],"facing":[0,-1,0],"width_mm":20,"length_mm":28,"depth_mm":6}"#,
    );
    assert!(reply.is_ok(), "{reply:?}");
    let after = saved(&mut docs);
    assert!(
        closed_and_outward(&after),
        "closed, every face wound the same way"
    );
    let new: Vec<[f64; 3]> = after
        .model
        .vertices
        .iter()
        .filter(|(v, _)| !before.model.vertices.contains_key(v))
        .map(|(_, p)| *p)
        .collect();
    let floor = new.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let lowest_old = before
        .model
        .vertices
        .values()
        .map(|p| p[1])
        .fold(f64::MAX, f64::min);
    assert!(
        new.iter()
            .any(|p| (p[1] - (lowest_old + 0.006)).abs() < 0.0015),
        "the floor sits about 6 mm in"
    );
    assert!(floor < 0.0, "nothing new strays to the top: {floor}");
}

#[test]
fn a_nostril_on_a_surface_facing_another_way_is_refused_and_nothing_changes() {
    let mut docs = Documents::new();
    docs.open("n", primitives::uv_sphere(0.1, 64, 48).unwrap_or_default())
        .ok();
    let before = saved(&mut docs);
    let reply = go(
        &mut docs,
        r#"{"command":"nostril_cut","center":[0.1,0,0],"facing":[0,-1,0],"width_mm":10,"length_mm":14,"depth_mm":6}"#,
    );
    assert!(reply.is_err(), "a side wall is not an underside: {reply:?}");
    assert_eq!(saved(&mut docs).model.vertices, before.model.vertices);
}

/// New vertices on the opening's edge (oval radius 0.9..1.1, at the surface),
/// as (oval radius, angle).
fn edge_of_hole(before: &Mesh, after: &Mesh) -> Vec<(f64, f64)> {
    after
        .model
        .vertices
        .iter()
        .filter(|(v, p)| !before.model.vertices.contains_key(v) && p[1] < -0.097)
        .map(|(_, p)| {
            let (u, w) = (p[0] / 0.010, p[2] / 0.014);
            ((u * u + w * w).sqrt(), w.atan2(u))
        })
        .filter(|(r, _)| (0.9..1.1).contains(r))
        .collect()
}

#[test]
fn the_hole_edge_follows_the_oval_however_coarse_or_fine_the_mesh_is() {
    for (segments, rings) in [(16, 12), (48, 36), (128, 96)] {
        let mut docs = Documents::new();
        docs.open(
            "n",
            primitives::uv_sphere(0.1, segments, rings).unwrap_or_default(),
        )
        .ok();
        let before = saved(&mut docs);
        let reply = go(
            &mut docs,
            r#"{"command":"nostril_cut","center":[0,-0.1,0],"facing":[0,-1,0],"width_mm":20,"length_mm":28,"depth_mm":6}"#,
        );
        assert!(reply.is_ok(), "{segments}x{rings}: {reply:?}");
        let after = saved(&mut docs);
        assert!(
            closed_and_outward(&after),
            "{segments}x{rings}: closed, one winding"
        );
        let edge = edge_of_hole(&before, &after);
        assert!(
            edge.len() >= 12,
            "{segments}x{rings}: {} edge points",
            edge.len()
        );
        let worst = edge
            .iter()
            .map(|(r, _)| (r - 1.0).abs())
            .fold(0.0, f64::max);
        assert!(
            worst < 0.02,
            "{segments}x{rings}: the edge strays {worst:.3} of the oval"
        );
        let mut angles: Vec<f64> = edge.iter().map(|(_, a)| *a).collect();
        angles.sort_by(f64::total_cmp);
        let gap = angles.windows(2).map(|w| w[1] - w[0]).fold(
            std::f64::consts::TAU - (angles[angles.len() - 1] - angles[0]),
            f64::max,
        );
        assert!(
            gap < 0.6,
            "{segments}x{rings}: the edge leaves a gap of {gap:.2} rad"
        );
        let inside_old = after
            .model
            .vertices
            .iter()
            .filter(|(v, p)| {
                before.model.vertices.contains_key(v)
                    && p[1] < -0.097
                    && (p[0] / 0.010).hypot(p[2] / 0.014) < 0.97
            })
            .count();
        assert_eq!(
            inside_old, 0,
            "{segments}x{rings}: no old vertex is left inside the oval"
        );
    }
}
