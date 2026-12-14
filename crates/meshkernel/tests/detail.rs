//! Local geometry and motion checks run on the same document commands as MCP.
mod common;

use genos_json::{parse, Value};
use genos_meshkernel::{document::Documents, primitives, Key, Mesh, Track};

fn read(mesh: Mesh, query: &str) -> Result<Value, String> {
    let mut docs = Documents::new();
    docs.open("test", mesh)?;
    let before = docs.revision("test")?;
    let result = docs.execute("test", "test", &parse(query)?, None);
    assert_eq!(docs.revision("test")?, before);
    result
}

fn number(reply: &Value, field: &str) -> f64 {
    reply.get(field).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

#[test]
fn skin_check_finds_unjoined_shells_even_when_they_overlap() -> Result<(), String> {
    let mut mesh = primitives::cuboid([0.08, 0.02, 0.1])?;
    let palm: Vec<_> = mesh.model.vertices.keys().copied().collect();
    mesh.add_part("hand", None, &palm, &[])?;
    let added = mesh.append(&primitives::cuboid([0.01, 0.005, 0.12])?);
    mesh.add_part("shell", Some("hand"), &added.added_vertices, &[])?;
    let bad = read(mesh.clone(), r#"{"command":"skin_check","part":"hand"}"#)?;
    assert_eq!(bad.get("ok"), Some(&Value::Bool(false)));
    assert_eq!(
        bad.get("body")
            .and_then(|v| v.get("skin_islands"))
            .and_then(Value::as_u64),
        Some(2)
    );
    let good = read(mesh, r#"{"command":"skin_check","part":"hand","separate":["shell"]}"#)?;
    assert_eq!(good.get("ok"), Some(&Value::Bool(true)));
    Ok(())
}

fn boot(upper: &str) -> Result<Mesh, String> {
    let mut mesh = primitives::cuboid([0.1, 0.2, 0.1])?;
    let ids: Vec<_> = mesh.model.vertices.keys().copied().collect();
    mesh.add_part("boot", None, &ids, &[])?;
    mesh.add_bone("shin", None, [0.0, 0.4, 0.0], Some([0.0; 3]))?;
    mesh.add_bone("foot", Some("shin"), [0.0; 3], Some([0.0, 0.0, 0.2]))?;
    for v in ids {
        let bone = if mesh.model.vertices[&v][1] > 0.0 {
            upper
        } else {
            "foot"
        };
        mesh.set_weights(&[v], &[(bone.to_owned(), 1.0)])?;
    }
    mesh.set_clip(
        "walk",
        1.0,
        vec![
            Track {
                bone: "shin".into(),
                keys: vec![
                    Key::turn(0.0, [0.0; 3]),
                    Key {
                        time: 1.0,
                        rotation: [0.0, 45.0, 0.0],
                        offset: [1.0, 0.0, 0.0],
                    },
                ],
            },
            Track {
                bone: "foot".into(),
                keys: vec![
                    Key::turn(0.0, [0.0; 3]),
                    Key::turn(0.5, [90.0, 0.0, 0.0]),
                    Key::turn(1.0, [0.0; 3]),
                ],
            },
        ],
    )?;
    Ok(mesh)
}

#[test]
fn a_boot_can_move_rigidly_and_still_leave_the_shin() -> Result<(), String> {
    let cuff =
        r#"{"command":"attachment_drift","clip":"walk","part":"boot","min":[-1,0,-1],"bone":"shin","samples":5}"#;
    let bad = read(boot("foot")?, cuff)?;
    assert_eq!(bad.get("vertices").and_then(Value::as_u64), Some(4));
    assert!((number(&bad, "time") - 0.5).abs() < 1e-9);
    assert!((number(&bad, "max") - 0.025_f64.sqrt()).abs() < 1e-9);
    let fixed = read(boot("shin")?, cuff)?;
    assert!(number(&fixed, "reference_travel") > 0.9);
    assert!(number(&fixed, "max") < 1e-9);
    let sole = r#"{"command":"attachment_drift","clip":"walk","part":"boot","max":[1,0,1],"bone":"foot"}"#;
    assert!(number(&read(boot("shin")?, sole)?, "max") < 1e-9);
    let ankle = r#"{"command":"attachment_drift","clip":"walk","part":"boot","bone":"foot","samples":5}"#;
    let reply = read(boot("shin")?, ankle)?;
    let edges = reply.get("edge_ratios").ok_or("missing edge ratios")?;
    assert_eq!(edges.get("count").and_then(Value::as_u64), Some(12));
    assert!(number(edges.get("min").ok_or("no min")?, "ratio") < 0.8);
    assert!(number(edges.get("max").ok_or("no max")?, "ratio") > 1.05);
    Ok(())
}

#[test]
fn a_linked_clip_moves_the_foot_too() -> Result<(), String> {
    let dir = common::unique_temp_dir();
    let path = dir.join("step.clips");
    std::fs::write(
        &path,
        r#"{"clips":[{"name":"step","duration":2,"tracks":[
        {"bone":"foot","keys":[{"time":0},{"time":1,"offset":[0.01,0,0]},{"time":2}]}
    ]}]}"#,
    )
    .map_err(|e| e.to_string())?;
    let mut mesh = boot("foot")?;
    mesh.links
        .clip_sets
        .push(genos_assets::AssetRef::path(path.to_string_lossy()));
    let result = read(
        mesh,
        r#"{"command":"attachment_drift","clip":"step","part":"boot","bone":"shin"}"#,
    );
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    let reply = result?;
    assert!((number(&reply, "max") - 0.01).abs() < 1e-9);
    assert!((number(&reply, "time") - 1.0).abs() < 1e-9);
    Ok(())
}

fn panel(ridge: f64) -> Result<Mesh, String> {
    let mut mesh = primitives::grid(2.0, 1.0, 2, 1)?;
    for p in mesh.model.vertices.values_mut() {
        *p = [p[0], p[2], if p[0].abs() < 0.01 { ridge } else { 0.0 }];
    }
    for (&face, corners) in &mesh.model.faces {
        // Disjoint UV islands with the same scale on either side of x = 0.
        let offset = if corners.iter().any(|v| mesh.model.vertices[v][0] < 0.0) {
            0.25
        } else {
            0.75
        };
        for &v in corners {
            let [x, y, _] = mesh.model.vertices[&v];
            mesh.model
                .uvs
                .entry(face)
                .or_default()
                .insert(v, [offset + x / 4.0, 0.5 + y / 4.0]);
        }
    }
    Ok(mesh)
}

#[test]
fn a_short_trace_finds_a_bend_and_ignores_uv_island_spacing() -> Result<(), String> {
    let line = r#"{"command":"surface_profile","line":[[-0.8,0],[0.8,0]],"samples":9,"texture_size":1024}"#;
    let flat = read(panel(0.0)?, line)?;
    assert!(number(&flat, "max_turn_degrees") < 1e-8);
    assert!((number(&flat, "median_texels_per_unit") - 256.0).abs() < 1e-8);
    let crease = read(panel(1.0)?, line)?;
    assert!((number(&crease, "max_turn_degrees") - 90.0).abs() < 1e-8);
    let sparse = read(
        panel(0.0)?,
        r#"{"command":"surface_profile","line":[[-2,0],[2,0]],"samples":9}"#,
    )?;
    assert_eq!(sparse.get("hits").and_then(Value::as_u64), Some(5));
    assert_eq!(sparse.get("median_texels_per_unit"), Some(&Value::Null));
    Ok(())
}

#[test]
fn a_miss_or_empty_box_is_not_a_clean_measurement() -> Result<(), String> {
    for line in ["[[0,1],[1,1]]", "[[0,0],[0,0]]"] {
        assert!(read(
            panel(0.0)?,
            &format!(r#"{{"command":"surface_profile","line":{line}}}"#)
        )
        .is_err());
    }
    let query = r#"{"command":"attachment_drift","clip":"walk","part":"boot","bone":"shin""#;
    for field in [
        r#","min":[1,1,1]"#,
        r#","min":[1,0,0],"max":[-1,1,1]"#,
        r#","samples":1"#,
        r#","samples":258"#,
        r#","typo":1"#,
    ] {
        assert!(read(boot("foot")?, &format!("{query}{field}}}")).is_err());
    }
    let valid = format!("{query}}}");
    for name in ["walk", "shin", "boot"] {
        assert!(read(boot("foot")?, &valid.replace(name, "absent")).is_err());
    }
    let mut bare = boot("shin")?;
    bare.model.weights.clear();
    assert!(read(bare, &valid).is_err());
    Ok(())
}
