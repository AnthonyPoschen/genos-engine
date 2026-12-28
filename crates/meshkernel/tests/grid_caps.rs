//! Grid caps share their rim with the side wall.
use genos_json::parse;
use genos_meshcheck::topology::check;
use genos_meshkernel::document::{starting_mesh, Documents};

#[test]
fn circular_caps_stay_closed_and_clear_of_slivers() -> Result<(), String> {
    for n in [10, 16, 20, 24, 32] {
        let spec = parse(&format!(
            r#"{{"primitive":{{"kind":"lathe","caps":"grid","profile":[[1,0],[1,0.5]],"segments":{n}}}}}"#
        ))?;
        let mut mesh = starting_mesh(&spec)?;
        assert_eq!(mesh.model.faces.len(), n + 2 * (n / 4) * (n / 2 - n / 4));
        for level in [0, 2] {
            if level > 0 {
                mesh.subdivide(level, &[])?;
            }
            assert!(mesh.model.faces.values().all(|f| f.len() == 4));
            assert_eq!(check(&mesh.model).failures(), Vec::<String>::new());
            let report =
                mesh.junk_report(&std::collections::BTreeSet::new(), 10., 160., 1, false)?;
            assert!(report.clean(), "{n} {level} {report:?}");
        }
    }
    Ok(())
}

#[test]
fn grid_caps_validate_parameters_and_respect_remaining_budget() -> Result<(), String> {
    let mut docs = Documents::new();
    docs.open("caps", starting_mesh(&parse("{}")?)?)?;
    for params in [
        r#""segments":5,"caps":"grid""#,
        r#""segments":4294967294,"caps":"grid""#,
        r#""closed":true,"caps":"grid""#,
        r#""caps":"other""#,
        r#""caps":false"#,
    ] {
        let spec = parse(&format!(
            r#"{{"primitive":{{"kind":"lathe","profile":[[1,0],[1,1],[1,2]],{params}}}}}"#
        ))?;
        assert!(starting_mesh(&spec).is_err());
    }
    let pole =
        parse(r#"{"primitive":{"kind":"lathe","profile":[[0,0],[1,0],[1,1]],"caps":"grid"}}"#)?;
    assert!(starting_mesh(&pole).is_err());
    let cmd = parse(
        r#"{"command":"add_primitive","part":"body","primitive":{"kind":"loft","sections":[[0,0,0,1,1],[1,0,0,1,0.5]],"segments":8,"caps":"grid"}}"#,
    )?;
    docs.execute(
        "caps",
        "agent",
        &parse(r#"{"command":"set_mesh_settings","max_faces":15}"#)?,
        None,
    )?;
    assert!(docs
        .execute("caps", "agent", &cmd, None)
        .is_err_and(|e| e.contains("max_faces")));
    assert!(docs.value("caps")?.model.faces.is_empty());
    docs.execute(
        "caps",
        "agent",
        &parse(r#"{"command":"set_mesh_settings","max_faces":16}"#)?,
        None,
    )?;
    docs.execute("caps", "agent", &cmd, None)?;
    assert_eq!(docs.value("caps")?.model.faces.len(), 16);
    docs.undo("caps", "agent")?;
    assert!(docs.value("caps")?.model.faces.is_empty());
    Ok(())
}
