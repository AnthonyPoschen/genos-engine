//! Part-scoped Catmull-Clark must leave detached neighbours unchanged.

use genos_json::parse;
use genos_meshkernel::document::Documents;
use genos_meshkernel::surface::Projection;
use genos_meshkernel::{primitives, Mesh};

fn pair() -> Result<Mesh, String> {
    let mut mesh = primitives::cuboid([1.0; 3])?;
    let mut other = primitives::cuboid([2.0; 3])?;
    for p in other.model.vertices.values_mut() {
        p[0] += 3.0;
    }
    let change = mesh.append(&other);
    mesh.add_part("shell", None, &change.added_vertices, &[])?;
    mesh.project_uvs(&[], Projection::Planar(1), 1.0)?;
    Ok(mesh)
}

fn run(docs: &mut Documents, command: &str) -> Result<(), String> {
    docs.execute("pair", "agent", &parse(command)?, None)?;
    Ok(())
}

#[test]
fn creased_shell_keeps_its_corners_and_preserves_the_neighbour() -> Result<(), String> {
    let before = pair()?;
    let mut docs = Documents::new();
    docs.open("pair", before.clone())?;
    run(
        &mut docs,
        r#"{"command":"subdivide","parts":["shell"],"levels":2,"crease_angle":45,"sharpness":2}"#,
    )?;
    let after = docs.value("pair")?;
    assert_eq!(after.model.faces.len(), 6 + 96);
    assert_eq!(after.parts["shell"].vertices.len(), 98);
    for (id, p) in &before.model.vertices {
        assert_eq!(after.model.vertices.get(id), Some(p));
    }
    for (id, face) in &before.model.faces {
        if !before.parts["shell"].vertices.contains(&face[0]) {
            assert_eq!(after.model.faces.get(id), Some(face));
            assert_eq!(after.model.uvs.get(id), before.model.uvs.get(id));
        }
    }
    docs.undo("pair", "agent")?;
    assert_eq!(docs.value("pair")?, &before);
    run(&mut docs, r#"{"command":"subdivide","parts":["shell"]}"#)?;
    let smooth = docs.value("pair")?;
    for (id, p) in &before.model.vertices {
        assert_eq!(
            smooth.model.vertices.get(id) != Some(p),
            before.parts["shell"].vertices.contains(id)
        );
    }
    Ok(())
}

#[test]
fn subdivision_rejects_partial_faces_and_counts_the_untouched_mesh() -> Result<(), String> {
    let mut mesh = pair()?;
    let face = *mesh.model.faces.keys().next().ok_or("missing face")?;
    mesh.add_part("patch", None, &[], &[face])?;
    let [a, b, ..] = mesh.model.faces[&face][..] else {
        return Err("missing edge".into());
    };
    let mut docs = Documents::new();
    docs.open("pair", mesh)?;
    run(
        &mut docs,
        r#"{"command":"set_mesh_settings","max_faces":29}"#,
    )?;
    let before = docs.value("pair")?.clone();
    for (params, reason) in [
        (r#""parts":[]"#, "nonempty"),
        (r#""parts":["missing"]"#, "missing"),
        (r#""parts":["patch"]"#, "crosses"),
        (r#""parts":["shell"]"#, "max_faces"),
    ] {
        assert!(
            run(&mut docs, &format!(r#"{{"command":"subdivide",{params}}}"#))
                .is_err_and(|e| e.contains(reason))
        );
        assert_eq!(docs.value("pair")?, &before);
    }
    run(
        &mut docs,
        r#"{"command":"set_mesh_settings","max_faces":30}"#,
    )?;
    let outside = format!(r#"{{"command":"subdivide","parts":["shell"],"creases":[[{a},{b},1]]}}"#);
    assert!(run(&mut docs, &outside).is_err_and(|e| e.contains("selected parts")));
    run(&mut docs, r#"{"command":"subdivide","parts":["shell"]}"#)?;
    assert_eq!(docs.value("pair")?.model.faces.len(), 30);
    Ok(())
}
