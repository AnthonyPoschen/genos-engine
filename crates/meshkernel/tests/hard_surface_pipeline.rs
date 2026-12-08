//! The hard-surface master and game-mesh steps: a creased subdivision by
//! angle keeps a block's corners, a box projection gives each side its own
//! island, and an equalized pack gives every island one texel density.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::Mesh;

#[test]
fn corner_normals_split_a_box_corner_and_smooth_a_sphere() {
    use genos_meshkernel::shade::HARD_EDGE_DEGREES;
    let cube = genos_meshkernel::primitives::cuboid([1.0, 1.0, 1.0]).expect("cube");
    for ((face, _), n) in cube.corner_normals(HARD_EDGE_DEGREES) {
        let p: Vec<[f64; 3]> = cube.model.faces[&face].iter().map(|v| cube.model.vertices[v]).collect();
        let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let f = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let len = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
        let along = (n[0] * f[0] + n[1] * f[1] + n[2] * f[2]) / len;
        assert!(along > 0.9999, "a 90 degree corner keeps each face's own normal: {along}");
    }
    // On a sphere every corner of a vertex shares one normal: the vertex's.
    let sphere = genos_meshkernel::primitives::uv_sphere(1.0, 24, 12).expect("sphere");
    let mut by_vertex: std::collections::BTreeMap<u64, [f64; 3]> = std::collections::BTreeMap::new();
    for ((_, v), n) in sphere.corner_normals(HARD_EDGE_DEGREES) {
        let first = *by_vertex.entry(v).or_insert(n);
        let d = (first[0] - n[0]).abs() + (first[1] - n[1]).abs() + (first[2] - n[2]).abs();
        assert!(d < 1e-9, "vertex {v}: its corners disagree by {d}");
    }
}

fn run(docs: &mut Documents, command: &str) -> Value {
    docs.execute("doc", "agent", &parse(command).expect("json"), None).expect("the command runs")
}

fn blocks() -> Documents {
    let mut docs = Documents::new();
    docs.open("doc", Mesh::new()).expect("open");
    run(&mut docs, r#"{"command":"add_primitive","part":"slab","at":[0,0,0],"primitive":{"kind":"cuboid","size":[0.2,0.05,0.1]}}"#);
    run(&mut docs, r#"{"command":"add_primitive","part":"bar","at":[0.5,0,0],"primitive":{"kind":"cuboid","size":[0.02,0.02,0.3]}}"#);
    docs
}

fn bounds(docs: &mut Documents) -> Vec<f64> {
    let parts = run(docs, r#"{"command":"parts"}"#);
    let slab = parts.get("parts").and_then(Value::as_array).expect("parts").iter().find(|p| p.get("name").and_then(Value::as_str) == Some("slab")).cloned().expect("slab");
    let b = slab.get("bounds").expect("bounds");
    ["min", "max"].iter().flat_map(|k| b.get(k).and_then(Value::as_array).expect("corner").iter().filter_map(Value::as_f64).collect::<Vec<_>>()).collect()
}

#[test]
fn a_crease_angle_subdivision_keeps_the_corners_and_a_plain_one_rounds_them() {
    let mut sharp = blocks();
    let before = bounds(&mut sharp);
    let reply = run(&mut sharp, r#"{"command":"subdivide","levels":2,"crease_angle":30}"#);
    assert_eq!(reply.get("check").and_then(|c| c.get("failures")).and_then(Value::as_array).map(<[Value]>::len), Some(0), "{reply:?}");
    let after = bounds(&mut sharp);
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 1e-9, "a creased block keeps its box: {before:?} {after:?}");
    }
    let mut soft = blocks();
    run(&mut soft, r#"{"command":"subdivide","levels":2}"#);
    let rounded = bounds(&mut soft);
    assert!(rounded[3] - rounded[0] < before[3] - before[0] - 0.01, "without creases the corners pull in: {rounded:?}");
    let refused = sharp.execute("doc", "agent", &parse(r#"{"command":"subdivide","levels":1,"crease_angle":200}"#).expect("json"), None);
    assert!(refused.is_err_and(|e| e.contains("crease_angle")));
}

#[test]
fn a_box_projection_gives_each_side_its_own_island_and_equalize_one_density() {
    let mut docs = blocks();
    run(&mut docs, r#"{"command":"project_uvs","projection":"box","size":1,"part":"slab"}"#);
    let islands = run(&mut docs, r#"{"command":"islands","summary":true}"#);
    // The slab's six sides are six islands of one face; the bar, not
    // projected and with no seams, is still one island of six.
    let sizes: Vec<u64> = islands.get("islands").and_then(Value::as_array).expect("islands").iter().filter_map(|i| i.get("faces").and_then(Value::as_u64)).collect();
    assert_eq!(sizes, [1, 1, 1, 1, 1, 1, 6], "{islands:?}");
    run(&mut docs, r#"{"command":"project_uvs","projection":"box","size":1}"#);
    // The bar's islands at a quarter of the slab's density, as an unwrap can leave them.
    run(&mut docs, r#"{"command":"project_uvs","projection":"box","size":4,"part":"bar"}"#);
    let plain = run(&mut docs, r#"{"command":"pack_uvs","texture_size":1024,"gap":0.002}"#);
    let spread = plain.get("uv").and_then(|u| u.get("texel_ratio")).and_then(Value::as_f64).expect("texel_ratio");
    assert!(spread > 3.0, "a plain pack keeps the 4 to 1 spread: {spread}");
    let packed = run(&mut docs, r#"{"command":"pack_uvs","texture_size":1024,"gap":0.002,"equalize":true}"#);
    assert_eq!(packed.get("islands").and_then(Value::as_u64), Some(12), "{packed:?}");
    let uv = packed.get("uv").expect("uv measure");
    let ratio = uv.get("texel_ratio").and_then(Value::as_f64).expect("texel_ratio");
    assert!(ratio < 1.05, "every island at one texel density: ratio {ratio}");
    assert_eq!(uv.get("out_of_range_faces").and_then(Value::as_u64), Some(0));
    let used = packed.get("used").and_then(Value::as_f64).expect("used");
    assert!(used > 0.3, "the islands no longer sit on top of each other: used {used}");
}
