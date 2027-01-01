use genos_foliage::grass::Grass;
use genos_json::parse;
use genos_math::Vec3;

const HISTORY: &str = r#"{
"litter":{
 "trees":{"sources":["fig"],"ratio":1,"radius":[0.6,2],"count":[24,24],"mix":[{"mesh":"leaf","weight":1,"scale":[0.02,0.04]}]},
 "shrubs":{"ratio":1,"radius":[0.1,0.3],"count":[2,2],"mix":[{"mesh":"twig","weight":1,"scale":[0.03,0.05]}]},
 "grass":{"ratio":1,"radius":[0.1,0.3],"count":[1,1],"mix":[{"mesh":"straw","weight":1,"scale":[0.02,0.03]}]},
 "rocks":{"ratio":1,"radius":[0.2,0.6],"count":[4,4],"mix":[{"mesh":"chip","weight":1,"scale":[0.04,0.06]}]}
},
"terrains":{
 "stand":{"ground":"litter","mix":[{"mesh":"fig","weight":1},{"mesh":"fern","weight":1}]},
 "path":{"ground":"dirt","coverage":0}
},
"templates":{
 "Bank":[{"terrain":"stand","weight":1,"clump":[3,8]}],
 "Trail":[{"terrain":"path","weight":1,"clump":[1,1]}]
},
"strokes":[]}"#;

const ZONE: &str = r#"{"template":"Bank","polygon":[[-8,-8],[8,-8],[8,8],[-8,8]],
"density":100,"length":[1,1],"width":0.01,"seed":124,
"plants":[[0,0,0,0.5,0.2,0.25]]}"#;

#[test]
fn nearby_trees_add_clusters_without_moving_the_first() -> Result<(), String> {
    let mut field = Grass::terrain_from_json(&parse(HISTORY)?, Vec3::ZERO, |_, _| Some(0.))?;
    field.apply_json(&parse(ZONE)?, |_, _| Some(0.))?;
    let first: Vec<_> = field.details().collect();
    assert_eq!(first.len(), 24);
    for piece in &first {
        assert_eq!(piece.mesh.as_deref(), Some("leaf"));
        assert!((0.6..=2.).contains(&piece.root.x.hypot(piece.root.z)));
        assert!((0.02..=0.04).contains(&piece.height));
    }
    field.apply_json(&parse(&ZONE.replace("[0,0,0,", "[2,0,0,"))?, |_, _| {
        Some(0.)
    })?;
    let grove: Vec<_> = field.details().collect();
    assert_eq!(grove.len(), 48);
    assert!(first.iter().all(|c| grove.contains(c)));
    let mut replay = Grass::terrain_from_json(&field.to_json(), Vec3::ZERO, |_, _| Some(0.))?;
    assert!(replay.details().eq(grove.iter().cloned()));
    replay.follow(Vec3::new(160., 0., 0.), |_, _| Some(0.))?;
    assert!(replay.details().next().is_none());
    replay.follow(Vec3::ZERO, |_, _| Some(0.))?;
    assert!(replay.details().eq(grove));
    Ok(())
}

#[test]
fn trail_and_object_footprints_mask_debris_on_a_slope() -> Result<(), String> {
    let history = HISTORY.replace(
        r#""strokes":[]"#,
        r#""exclusions":[{"polygon":[[0.4,-3],[3,-3],[3,3],[0.4,3]]}],"strokes":[]"#,
    );
    let mut field = Grass::terrain_from_json(&parse(&history)?, Vec3::ZERO, |_, _| Some(0.))?;
    let slope = |x: f32, _| Some(x * 0.2);
    field.apply_json(&parse(ZONE)?, slope)?;
    let exposed: Vec<_> = field.details().collect();
    assert!(exposed.iter().all(|c| c.root.x + c.height < 0.4));
    field.apply_json(&parse(r#"{"template":"Trail","polygon":[[-3,-3],[3,-3],[3,-0.1],[-3,-0.1]],"density":100,"length":[1,1],"width":0.01,"seed":22}"#)?,slope)?;
    let masked: Vec<_> = field.details().collect();
    assert!(!masked.is_empty() && masked.len() < exposed.len());
    for c in masked {
        assert!(c.root.z - c.height > -0.1);
        assert_eq!(c.root.y.to_bits(), (c.root.x * 0.2).to_bits());
        assert!(exposed.contains(&c));
    }
    Ok(())
}

#[test]
fn grass_and_template_plants_drop_their_own_material() -> Result<(), String> {
    let mut field = Grass::terrain_from_json_with_trees(
        &parse(HISTORY)?,
        Vec3::ZERO,
        vec!["fig".into()],
        |_, _| Some(0.),
    )?;
    field.apply_json(&parse(r#"{"center":[0,0],"radius":12,"density":100,"length":[0.1,0.1],"width":0.01,"seed":42}"#)?,|_,_|Some(0.))?;
    assert!(field.details().any(|c| c.mesh.as_deref() == Some("straw")));
    field.apply_json(&parse(r#"{"template":"Bank","center":[0,0],"radius":22,"density":225,"length":[1,1],"width":0.01,"seed":39}"#)?,|_,_|Some(0.))?;
    assert!(field.details().any(|c| c.mesh.as_deref() == Some("leaf")));
    assert!(field.details().any(|c| c.mesh.as_deref() == Some("twig")));
    assert!(!field.details().any(|c| c.mesh.as_deref() == Some("straw")));
    Ok(())
}

#[test]
fn rock_chips_are_rigid_details_and_do_not_become_extra_obstacles() -> Result<(), String> {
    let mut field = Grass::terrain_from_json(&parse(HISTORY)?, Vec3::ZERO, |_, _| Some(0.))?;
    let zone = ZONE.replace(
        r#""plants":"#,
        r#""formation":{"diameter":1,"gap":0,"exposure":0.4,"slope":1,"clumping":0.7},"plants":"#,
    );
    field.apply_json(&parse(&zone)?, |_, _| Some(0.))?;
    assert_eq!(field.planted_instances().len(), 1);
    assert_eq!(
        field
            .details()
            .filter(|c| c.mesh.as_deref() == Some("chip"))
            .count(),
        4
    );
    Ok(())
}

#[test]
fn overlapping_crowns_deepen_the_ground_without_filling_a_path() -> Result<(), String> {
    let mut grove = Grass::terrain_from_json(&parse(HISTORY)?, Vec3::ZERO, |_, _| Some(0.))?;
    grove.apply_json(&parse(ZONE)?, |_, _| Some(0.))?;
    let alone = grove.deposits()[&[0, 0]];
    assert!(alone[0] > 0 && alone[1] == 0);
    grove.apply_json(&parse(&ZONE.replace("[0,0,0,", "[1,0,0,"))?, |_, _| {
        Some(0.)
    })?;
    let dense = grove.deposits();
    assert!(dense[&[0, 0]][0] > alone[0]);
    let snapshot = grove.to_json();
    let replay = Grass::terrain_from_json(&snapshot, Vec3::ZERO, |_, _| Some(0.))?;
    assert_eq!(dense, replay.deposits());
    let genos_json::Value::Object(mut fields) = snapshot else {
        unreachable!()
    };
    fields.push((
        "exclusions".into(),
        parse(r#"[{"polygon":[[-1,-4],[1,-4],[1,4],[-1,4]]}]"#)?,
    ));
    let path = Grass::terrain_from_json(&genos_json::Value::Object(fields), Vec3::ZERO, |_, _| {
        Some(0.)
    })?;
    assert!(!path.deposits().contains_key(&[0, 0]));
    Ok(())
}
