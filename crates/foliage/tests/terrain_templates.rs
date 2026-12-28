use genos_foliage::grass::{Grass, Ground};
use genos_math::Vec3;

const PAINT: &str = r#"{
"terrains":{
  "soil":{"ground":"dirt","coverage":0},
  "stand":{"ground":"litter","mix":[{"mesh":"tree","weight":2},{"mesh":"fern","weight":1,"scale":[2,3]}]}
},
"templates":{
  "grove":[{"terrain":"soil","weight":3,"clump":[3,8]},{"terrain":"stand","weight":1,"clump":[6,10]}],
  "trail":[{"terrain":"soil","weight":1,"clump":[1,1]}]
},
"strokes":[
  {"template":"grove","center":[0,0],"radius":800,"density":225,"length":[1,1],"width":0.02,"seed":39},
  {"template":"trail","center":[0,0],"radius":20,"density":225,"length":[1,1],"width":0.02,"seed":11}
]}"#;

fn field(text: &str) -> Result<Grass, String> {
    Grass::terrain_from_json_with_trees(
        &genos_json::parse(text)?,
        Vec3::ZERO,
        vec!["tree".into()],
        |_, _| Some(0.),
    )
}

#[test]
fn weighted_patches_rescale_without_reshuffling() -> Result<(), String> {
    let a = field(PAINT)?;
    let b = field(&PAINT.replace("\"seed\":39", "\"seed\":39,\"patch_scale\":2"))?;
    let mut litter = 0;
    let mut edges = 0;
    for z in -200i16..200 {
        let mut previous = None;
        for x in -200i16..200 {
            let p = [f32::from(x), f32::from(z)];
            let ground = a.ground_at(0, p);
            assert_eq!(ground, b.ground_at(0, p.map(|v| 2. * v)));
            litter += usize::from(ground == Ground::Litter);
            edges += usize::from(previous.is_some_and(|v| v != ground));
            previous = Some(ground);
        }
    }
    // The target is one quarter litter, with long runs instead of independent metre samples.
    assert!((35200..44800).contains(&litter), "{litter} litter samples");
    assert!(edges < 20000, "{edges} changes along 160 km of transects");
    Ok(())
}

#[test]
fn bare_override_masks_both_tree_and_fern_roots_after_reload() -> Result<(), String> {
    let field = field(PAINT)?;
    let saved = field.to_json();
    let replay =
        Grass::terrain_from_json_with_trees(&saved, Vec3::ZERO, vec!["tree".into()], |_, _| {
            Some(0.)
        })?;
    let trees = replay.painted_trees([0., 0.], 180.);
    assert!(!trees.is_empty());
    assert!(replay.clumps().next().is_some());
    for c in replay.clumps().chain(trees) {
        let p = [c.root.x, c.root.z];
        assert!(!replay.contains_point(1, p));
        assert_eq!(replay.ground_at(0, p), Ground::Litter);
        match c.mesh.as_deref() {
            Some("fern") => assert!((2.0..=3.0).contains(&c.height)),
            Some("tree") => assert_eq!(c.height.to_bits(), 1f32.to_bits()),
            _ => panic!("unexpected plant on litter"),
        }
    }
    assert_eq!(
        field.painted_trees([0., 0.], 180.),
        replay.painted_trees([0., 0.], 180.)
    );
    assert!(field.clumps().eq(replay.clumps()));
    Ok(())
}

#[test]
fn reject_missing_links_and_invalid_patch_parameters() {
    for (old, new) in [
        ("\"template\":\"grove\"", "\"template\":\"bog\""),
        ("\"terrain\":\"soil\"", "\"terrain\":\"missing\""),
        ("[3,8]", "[8,3]"),
        ("\"coverage\":0", "\"coverage\":1.1"),
        (r#""weight":3"#, r#""weight":3,"variance":1.01"#),
        (r#""weight":3"#, r#""weight":3,"region":0"#),
        ("\"weight\":3", "\"weight\":0"),
        ("\"seed\":39", "\"seed\":39,\"patch_scale\":0"),
    ] {
        assert!(field(&PAINT.replace(old, new)).is_err(), "{new}");
    }
}

#[test]
fn edges_are_directional_and_leave_the_planting_intact() -> Result<(), String> {
    use genos_foliage::grass::{Edge, EdgePattern};
    let original = field(PAINT)?;
    let edited = field(&PAINT.replace(
        r#""coverage":0"#,
        r#""coverage":0,"edge":{"blend":0},"edges":{"stand":{"blend":0.75,"pattern":"dirty"}}"#,
    ))?;
    let layers = edited.terrain_layers(0);
    assert_eq!(
        layers[0].edge(1),
        Edge {
            blend: 0.75,
            pattern: EdgePattern::Dirty
        }
    );
    assert_eq!(layers[1].edge(0), Edge::default());
    assert!(original.clumps().eq(edited.clumps()));
    assert_eq!(
        original.painted_trees([0., 0.], 120.),
        edited.painted_trees([0., 0.], 120.)
    );
    for rule in [
        r#""edge":{"blend":1.1}"#,
        r#""edge":{"pattern":"invalid"}"#,
        r#""edges":{"missing":{}}"#,
        r#""edges":{"soil":{}}"#,
    ] {
        assert!(
            field(&PAINT.replace(r#""coverage":0"#, rule)).is_err(),
            "{rule}"
        );
    }
    Ok(())
}

#[test]
fn ground_materials_survive_reopening_with_unused_swatches() -> Result<(), String> {
    use genos_foliage::grass::Material;
    let sand = Material {
        low: [133, 93, 72],
        high: [250, 219, 160],
        scale: 0.5,
    };
    let paint = PAINT
        .replace(
            r#""terrains":"#,
            r#""materials":{
        "Dry sand":{"low":[133,93,72],"high":[250,219,160],"scale":0.5},
        "Mud":{"low":[12,8,3],"high":[128,87,46],"scale":2}
    },"terrains":"#,
        )
        .replace(r#""ground":"dirt""#, r#""ground":"Dry sand""#);
    let saved = field(&paint)?.to_json();
    let replay =
        Grass::terrain_from_json_with_trees(&saved, Vec3::ZERO, vec!["tree".into()], |_, _| {
            Some(0.)
        })?;
    assert_eq!(replay.ground_at(1, [0.; 2]), Ground::Custom(sand));
    let materials = replay
        .materials()
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(materials["Dry sand"], sand);
    assert_eq!(materials["Mud"].low, [12, 8, 3]);
    assert_eq!(Material::parse(&sand.to_json())?, sand);
    for (old, new) in [
        ("Dry sand", "grass"),
        ("Mud", ""),
        ("[12,8,3]", "[12,8,256]"),
        ("[12,8,3]", "[12,8]"),
        ("[12,8,3]", "[12,8,1.1]"),
        (r#""scale":2"#, r#""scale":0"#),
        (r#""ground":"Dry sand""#, r#""ground":"Missing""#),
    ] {
        assert!(field(&paint.replace(old, new)).is_err(), "{old} -> {new}");
    }
    Ok(())
}

#[test]
fn seeded_regions_vary_the_local_share_of_ground_within_one_group() -> Result<(), String> {
    let text = PAINT.replace(r#""weight":3"#, r#""weight":3,"variance":0.8,"region":90"#);
    let normal = field(PAINT)?;
    let varied = field(&text)?;
    let scaled = field(&text.replace(r#""seed":39"#, r#""seed":39,"patch_scale":2"#))?;
    let other = field(&text.replace(r#""seed":39"#, r#""seed":40"#))?;
    assert_eq!(
        varied.template_regions("grove").collect::<Vec<_>>(),
        [(0.8, 90.), (0., 100.)]
    );
    let soil = &varied.terrain_layers(0)[0];
    let mut increase = 0;
    let mut decrease = 0;
    let mut changed_seed = 0;
    // Compare the same 40 m squares with and without regional variation.
    for i in -5i16..=5 {
        for j in -5i16..=5 {
            let centre = [f32::from(i) * 90., f32::from(j) * 90.];
            let weight = soil.local_weight(centre);
            assert!((0.599..=5.401).contains(&weight));
            if (weight - other.terrain_layers(0)[0].local_weight(centre)).abs() > 0.5 {
                changed_seed += 1;
            }
            let mut delta = 0;
            for dx in -10i16..10 {
                for dz in -10i16..10 {
                    let p = [
                        centre[0] + 2. * f32::from(dx),
                        centre[1] + 2. * f32::from(dz),
                    ];
                    let actual = varied.ground_at(0, p);
                    assert_eq!(actual, scaled.ground_at(0, p.map(|v| v * 2.)));
                    delta += i32::from(actual == Ground::Dirt)
                        - i32::from(normal.ground_at(0, p) == Ground::Dirt);
                }
            }
            increase += i32::from(delta > 20 && weight > 3.);
            decrease += i32::from(delta < -20 && weight < 3.);
        }
    }
    assert!(
        increase >= 10 && decrease >= 10,
        "{increase} richer, {decrease} poorer"
    );
    assert!(
        changed_seed > 40,
        "{changed_seed} regions changed with a new seed"
    );
    Ok(())
}
