use genos_foliage::grass::Grass;
use genos_json::parse;
use genos_math::Vec3;

fn flat(_: f32, _: f32) -> Option<f32> {
    Some(0.)
}

#[test]
fn footprints_survive_new_brushes_and_reloads_without_erasing_the_ground() -> Result<(), String> {
    let source = parse(
        r#"{"strokes":[],"exclusions":[
    {"polygon":[[-2,-30],[2,-30],[2,30],[-2,30]],"clearance":2,"source":"fence"},
    {"polygon":[[100,0],[101,0],[101,1]]},
    {"polygon":[[200,0],[201,0],[201,1]]},
    {"polygon":[[300,0],[301,0],[301,1]]},
    {"polygon":[[-400,0],[-401,0],[-401,1]]}
    ]}"#,
    )?;
    let eye = Vec3::ZERO;
    let mut field =
        Grass::terrain_from_json_with_trees(&source, eye, vec!["tree.glb".into()], flat)?;
    let lawn = parse(
        r#"{"center":[0,0],"radius":8,"length":[0.1,0.15],"density":110,"width":0.01,"seed":1}"#,
    )?;
    field.apply_json(&lawn, flat)?;
    assert!(field.contains_point(0, [0., 0.]));
    assert!(field.clumps().any(|c| c.root.x.abs() < 4.));
    assert!(field
        .clumps()
        .all(|c| c.root.x.abs() > 2. + c.grass_radius().unwrap()));
    let mut brush = Grass::from_json(&source, flat)?;
    brush.apply_json(&lawn, flat)?;
    assert!(brush.root_count() > 0);
    assert!(brush
        .batches()
        .flat_map(genos_foliage::strand::Batch::roots)
        .all(|r| r.position.x.abs() > 2.));
    assert_eq!(brush.to_json().get("exclusions"), source.get("exclusions"));
    let mixed = parse(
        r#"{"center":[0,0],"radius":25,"length":[1,1],"density":225,"width":0.01,"seed":3,
    "mix":[{"mesh":"tree.glb","weight":1,"scale":[8,8]},{"mesh":"bush.glb","weight":1,"scale":[2,2]}]}"#,
    )?;
    field.apply_json(&mixed, flat)?;
    let doc = field.to_json();
    assert_eq!(doc.get("exclusions"), source.get("exclusions"));
    let reloaded = Grass::terrain_from_json_with_trees(&doc, eye, vec!["tree.glb".into()], flat)?;
    for grass in [&field, &reloaded] {
        assert_eq!(grass.exclusion_count(), 5);
        let trees = grass.painted_trees([0., 0.], 25.);
        assert!(!trees.is_empty());
        assert!(trees.iter().all(|t| t.root.x.abs() > 4. + t.height * 0.5));
        assert!(grass
            .clumps()
            .any(|p| p.mesh.as_deref() == Some("bush.glb")));
        assert!(grass.clumps().all(|c| c.root.x.abs() > 4. + c.height));
    }
    Ok(())
}

#[test]
fn rejects_invalid_exclusions() -> Result<(), String> {
    for entry in [
        r#"{"polygon":[[1,1],[2,2]]}"#,
        r#"{"polygon":[[0,0],[0,1],[1,0]],"clearance":-1}"#,
    ] {
        let doc = parse(&format!(r#"{{"exclusions":[{entry}],"strokes":[]}}"#))?;
        let err = Grass::terrain_from_json(&doc, Vec3::ZERO, flat).unwrap_err();
        assert!(err.contains("exclusion 0"), "{err}");
    }
    Ok(())
}
