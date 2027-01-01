use genos_foliage::grass::{planted_instances, Grass};
use genos_math::Vec3;

const HISTORY: &str = r#"{
"terrains":{"beds":{"ground":"dirt","grass_density":0,"plant_density":1,
"mix":[{"mesh":"fern","weight":1,"scale":[1,3]},{"mesh":"tree","weight":3,"scale":[2,4]}]}},
"templates":{"Bank":[{"terrain":"beds","weight":1,"clump":[3,8]}]},
"strokes":[
{"center":[0,0],"radius":10,"density":20,"length":[0.1,0.2],"width":0.003,"seed":123},
{"template":"Bank","polygon":[[-8,-8],[8,-8],[8,8],[-8,8]],
"density":100,"length":[1,1],"width":0.01,"seed":124,
"plants":[[1,2,3,0.5,0.2,0.25],[-1,4,0,1,0.3,1],[9,4,0,1,0.3,1]]}
]}"#;

#[test]
fn planted_sites_are_selectable_without_replacing_the_lawn() -> Result<(), String> {
    let doc = genos_json::parse(HISTORY)?;
    let field =
        Grass::terrain_from_json_with_trees(&doc, Vec3::ZERO, vec!["tree".into()], |_, _| {
            Some(0.)
        })?;
    assert_eq!(field.strokes().len(), 2);
    assert!(!field.is_plant_layer(0));
    assert!(field.is_plant_layer(1));
    assert_eq!(field.template(1), Some("Bank"));
    assert_eq!(field.polygon(1).map(<[_]>::len), Some(4));
    assert!(field.contains_point(1, [1., 3.]));
    let roots: Vec<_> = field.clumps().map(|c| c.root).collect();
    assert!(roots.iter().any(|v| v.x.abs() < 1. && v.z.abs() < 1.));
    assert!(field.painted_trees([0., 0.], 20.).is_empty());
    assert_eq!(field.procedural_mesh_ids().count(), 0);
    assert_eq!(field.mesh_ids().count(), 2);
    let mut base = Grass::terrain(Vec3::ZERO);
    base.apply(field.strokes()[0], |_, _| Some(0.))?;
    assert_eq!(roots, base.clumps().map(|c| c.root).collect::<Vec<_>>());
    for sites in [
        field.planted_instances(),
        planted_instances(&doc)?,
        planted_instances(&field.to_json())?,
    ] {
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0].mesh.as_deref(), Some("fern"));
        assert_eq!(sites[0].root, Vec3::new(1., 2., 3.));
        assert_eq!(sites[0].yaw.to_bits(), 0.5f32.to_bits());
        assert_eq!(sites[0].height.to_bits(), 1.5f32.to_bits());
        assert_eq!(sites[1].mesh.as_deref(), Some("tree"));
        assert_eq!(sites[1].height.to_bits(), 4f32.to_bits());
    }
    Ok(())
}

#[test]
fn editing_the_template_changes_the_plants_at_saved_sites() -> Result<(), String> {
    let bare = genos_json::parse(&HISTORY.replace("plant_density\":1", "plant_density\":0"))?;
    assert!(planted_instances(&bare)?.is_empty());
    let scaled = genos_json::parse(&HISTORY.replace("[1,3]", "[2,6]"))?;
    assert_eq!(
        planted_instances(&scaled)?[0].height.to_bits(),
        3f32.to_bits()
    );
    let invalid = genos_json::parse(&HISTORY.replace("0.25", "1.25"))?;
    assert!(planted_instances(&invalid).is_err());
    Ok(())
}

#[test]
fn one_zone_seed_replays_thickets_and_open_patches() -> Result<(), String> {
    let doc = genos_json::parse(HISTORY)?;
    let field = Grass::terrain_from_json(&doc, Vec3::ZERO, |_, _| None)?;
    let draw = |seed: u32| -> Result<_, String> {
        let mut zone = genos_json::parse(&format!(
            r#"{{"template":"Bank","polygon":[[16,16],[176,16],[176,176],[16,176]],
            "density":100,"length":[1,1],"width":0.01,"seed":{seed}}}"#
        ))?;
        let mut patches = [0; 100];
        field.plant_zone(&mut zone, None, 0.1, 2., |x, z, _| {
            let index = |p: f32| (1_u16..=10).filter(|i| p >= f32::from(*i) * 16.).count() - 1;
            patches[index(z) * 10 + index(x)] += 1;
            Some(0.)
        })?;
        Ok((zone, patches))
    };
    let (zone, counts) = draw(723)?;
    assert_eq!(zone, draw(723)?.0);
    assert_ne!(counts, draw(724)?.1);
    assert!(counts.iter().any(|&n| n < 24), "no gaps: {counts:?}");
    assert!(counts.iter().any(|&n| n > 46), "no thickets: {counts:?}");
    Ok(())
}
