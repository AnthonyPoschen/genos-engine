use genos_foliage::grass::Grass;
use genos_math::Vec3;

fn flat(_: f32, _: f32) -> Option<f32> {
    Some(3.)
}

#[test]
fn concave_fern_bed_restores_its_outline_and_both_sizes_after_travel() -> Result<(), String> {
    let source = genos_json::parse(
        r#"{"strokes":[{
        "center":[0,0],"radius":1,"length":[1,1],"density":225,"width":0.02,"seed":112,
        "polygon":[[-80000,73000],[-79980,73000],[-79980,73006],[-79994,73006],[-79994,73020],[-80000,73020]],
        "mix":[{"mesh":"fern.glb","weight":1,"scale":[0.5,0.7]},
               {"mesh":"fern.glb","weight":1,"scale":[2,4]}]
    }]}"#,
    )?;
    let eye = Vec3::new(-79990., 4., 73010.);
    let field = Grass::terrain_from_json(&source, eye, flat)?;
    assert_eq!(field.polygon(0).map(<[_]>::len), Some(6));
    assert!(field.contains_point(0, [-79994., 73006.]));
    assert!(!field.contains_point(0, [-79993., 73007.]));
    assert_eq!(field.mesh_ids().count(), 1);
    assert_eq!(field.scales(0), vec![[0.5, 0.7], [2., 4.]]);
    let actual: Vec<_> = field.clumps().collect();
    let mut small = 0;
    let mut large = 0;
    for c in &actual {
        assert_eq!(c.mesh.as_deref(), Some("fern.glb"));
        assert!((-80000. ..=-79980.).contains(&c.root.x));
        assert!((73000. ..=73020.).contains(&c.root.z));
        assert!(c.root.x <= -79994. || c.root.z <= 73006.);
        match c.height {
            0.5..=0.7 => small += 1,
            2.0..=4.0 => large += 1,
            _ => return Err("height outside either scale range".into()),
        }
    }
    assert!(small > 100 && large > 100);
    assert!(actual.iter().any(|c| c.height > 3.));
    let saved = field.to_json();
    let mut reopened = Grass::terrain_from_json(&saved, Vec3::ZERO, flat)?;
    assert!(reopened.clumps().next().is_none());
    reopened.follow(eye, flat)?;
    assert_eq!(reopened.clumps().collect::<Vec<_>>(), actual);
    assert_eq!(reopened.to_json(), saved);
    Ok(())
}

#[test]
fn triangular_eraser_respects_diagonal_and_rejected_edits_change_nothing() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let base = genos_json::parse(
        r#"{"center":[0,0],"radius":20,"length":[0.4,0.6],"density":200,"width":0.01,"seed":73}"#,
    )?;
    field.apply_json(&base, flat)?;
    let erase = genos_json::parse(
        r#"{"polygon":[[0,0],[15,0],[0,15]],"length":[0.4,0.6],"density":0,"width":0.01,"seed":73}"#,
    )?;
    let kept: Vec<_> = field
        .clumps()
        .filter(|c| c.root.x < 0. || c.root.z < 0. || c.root.x + c.root.z > 15.)
        .collect();
    assert!(kept.len() < field.clumps().count());
    field.apply_json(&erase, flat)?;
    assert_eq!(field.clumps().collect::<Vec<_>>(), kept);
    let before = field.to_json();
    for invalid in [
        r#""polygon":[[0,0],[5,5],[0,5],[5,0]]"#,
        r#""polygon":[[0,0],[1,0],[2,0]]"#,
        r#""polygon":[[0,0],[1,0],[1,0],[0,1]]"#,
        r#""polygon":[]"#,
        r#""mix":[{"mesh":"fern.glb","weight":1,"scale":[3,1]}]"#,
        r#""mix":[{"mesh":"fern.glb","weight":1,"scale":[0,1]}]"#,
    ] {
        let stroke = genos_json::parse(&format!(
            r#"{{"center":[0,0],"radius":20,"length":[1,1],"density":8,"width":0.01,"seed":7,{invalid}}}"#
        ))?;
        assert!(field.apply_json(&stroke, flat).is_err());
        assert_eq!(field.to_json(), before);
    }
    Ok(())
}
