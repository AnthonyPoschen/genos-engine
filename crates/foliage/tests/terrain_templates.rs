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
        (r#""coverage":0"#, r#""grass_density":1"#),
        (r#""coverage":0"#, r#""grass_density":0,"plant_density":1.1"#),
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

#[test]
fn ground_detail_follows_terrain_without_displacing_tall_plants() -> Result<(), String> {
    let paint = PAINT
        .replace("\"radius\":800", "\"radius\":60")
        .replace("\"radius\":20", "\"radius\":2")
        .replace("[1,1],\"width\"", "[2,3],\"width\"");
    let plants = field(&paint)?;
    let mut ground = field(&paint.replace(
        r#""coverage":0"#,
        r#""coverage":0,"detail":{"density":4,"mix":[{"mesh":"pebble","weight":1,"scale":[0.02,0.06]}]}"#,
    ))?;
    assert_eq!(ground.detail_meshes().collect::<Vec<_>>(), ["pebble"]);
    assert_eq!(
        ground.template_detail_meshes("grove").collect::<Vec<_>>(),
        ["pebble"]
    );
    assert!(plants.mesh_ids().eq(ground.mesh_ids()));
    assert!(plants.clumps().next().is_some());
    assert!(plants.clumps().eq(ground.clumps()));
    assert_eq!(
        plants.painted_trees([0., 0.], 60.),
        ground.painted_trees([0., 0.], 60.)
    );
    let details: Vec<_> = ground.details().collect();
    assert!(!details.is_empty());
    for c in &details {
        let p = [c.root.x, c.root.z];
        assert_eq!(
            ground.ground_at(usize::from(ground.contains_point(1, p)), p),
            Ground::Dirt
        );
        assert_eq!(c.mesh.as_deref(), Some("pebble"));
        assert!((0.02..=0.06).contains(&c.height));
    }
    ground.follow(Vec3::new(100., 0., 0.), |_, _| Some(0.))?;
    assert!(ground.details().next().is_none());
    ground.follow(Vec3::ZERO, |_, _| Some(0.))?;
    assert_eq!(details, ground.details().collect::<Vec<_>>());
    Ok(())
}

#[test]
fn detail_density_counts_only_the_unmasked_ground() -> Result<(), String> {
    let text = r#"{
      "terrains":{"stone":{"ground":"dirt","coverage":0,
        "detail":{"density":16,"mix":[{"mesh":"gravel","weight":1}]}}},
      "templates":{"road":[{"terrain":"stone","weight":1,"clump":[1,1]}]},
      "strokes":[
        {"template":"road","center":[0,0],"radius":30,"density":1,"length":[1,1],"width":0.02,"seed":7},
        {"center":[0,0],"radius":2,"density":0,"length":[1,1],"width":0.02,"seed":8}
      ]}"#;
    let grass = field(text)?;
    for c in grass.details() {
        assert!(!grass.contains_point(1, [c.root.x, c.root.z]));
    }
    let square = |c: &genos_foliage::grass::Clump| {
        (4.0..8.0).contains(&c.root.x) && (0.0..4.0).contains(&c.root.z)
    };
    assert_eq!(grass.details().filter(square).count(), 16 * 16);
    let thinner = field(&text.replace("\"density\":16", "\"density\":4.5"))?;
    assert!((45..=100).contains(&thinner.details().filter(square).count()));
    assert!(field(&text.replace("\"density\":16", "\"density\":17")).is_err());
    assert!(field(&text.replace(r#"{"mesh":"gravel","weight":1}"#, "")).is_err());
    Ok(())
}

#[test]
fn only_short_grass_gains_infill_in_a_tall_template() -> Result<(), String> {
    let paint = r#"{
      "terrains":{"pasture":{"ground":"grass","mix":[
        {"mesh":"grass:1","weight":1,"scale":[0.2,0.5]},
        {"mesh":"grass:1","weight":1,"scale":[0.1,1]},
        {"mesh":"fern","weight":1,"scale":[0.1,0.3]},
        {"mesh":"grass:3","weight":1}
      ]}},
      "templates":{"field":[{"terrain":"pasture","weight":1,"clump":[1,1]}]},
      "strokes":[
        {"template":"field","center":[0,0],"radius":32,"density":225,"length":[0.31,0.69],"width":0.02,"seed":7}
      ]}"#;
    let pasture = field(paint)?;
    let tall = field(&paint.replace("[0.2,0.5]", "[0.2,0.6]"))?;
    assert!(tall.clumps().all(|c| c.variant < 24));
    let infill: Vec<_> = pasture.clumps().filter(|c| c.variant >= 24).collect();
    assert!(infill.len() > 1000);
    for c in &infill {
        assert_eq!(c.mesh.as_deref(), Some("grass:1"));
        assert!((0.062..=0.345).contains(&c.height));
    }
    let unchanged = |c: &genos_foliage::grass::Clump| c.mesh.as_deref() != Some("grass:1");
    assert!(pasture
        .clumps()
        .filter(unchanged)
        .eq(tall.clumps().filter(unchanged)));
    Ok(())
}

#[test]
fn detail_spreads_into_grass_without_changing_the_ground() -> Result<(), String> {
    let text = r#"{
      "terrains":{
        "meadow":{"ground":"grass","mix":[{"mesh":"grass:0","weight":1}]},
        "bank":{"ground":"dirt","coverage":0,
          "detail":{"density":16,"spread":5,"grass_scale":0.3,"mix":[{"mesh":"stone","weight":1}]}}
      },
      "templates":{"shore":[{"terrain":"meadow","weight":1,"clump":[4,8]},
                            {"terrain":"bank","weight":1,"clump":[4,8]}]},
      "strokes":[{"template":"shore","center":[0,0],"radius":10,"density":96,
                  "length":[0.2,0.2],"width":0.02,"seed":7}]
    }"#;
    let local = field(&text.replace("\"spread\":5", "\"spread\":0"))?;
    let shore = field(text)?;
    assert!(shore.clumps().any(|c| c.height < 0.1));
    assert!(shore.clumps().any(|c| c.height > 0.19));
    assert!(local.clumps().all(|c| c.height > 0.19));
    let mut beyond = 0;
    for stone in shore.details() {
        let p = [stone.root.x, stone.root.z];
        assert!(shore.contains_point(0, p));
        assert_eq!(shore.ground_at(0, p), local.ground_at(0, p));
        if local.ground_at(0, p) == Ground::Grass {
            beyond += 1;
        }
    }
    assert!(beyond > 20, "only {beyond} stones reached the grass");
    assert!(local
        .details()
        .all(|c| local.ground_at(0, [c.root.x, c.root.z]) == Ground::Dirt));
    assert!(field(&text.replace("\"spread\":5", "\"spread\":-1")).is_err());
    Ok(())
}

#[test]
fn independent_densities_keep_the_other_roots_after_reload() -> Result<(), String> {
    let sample = |grass: f32, plants: f32| -> Result<_, String> {
        let paint = format!(
            r#"{{
          "terrains":{{"bank":{{"ground":"grass","grass_density":{grass},"plant_density":{plants},
            "mix":[{{"mesh":"grass:0","weight":200}},{{"mesh":"fern","weight":1}},{{"mesh":"tree","weight":1}}]}}}},
          "templates":{{"shore":[{{"terrain":"bank","weight":1,"clump":[3,8]}}]}},
          "strokes":[{{"template":"shore","center":[0,0],"radius":80,"density":225,"length":[1,1],"width":0.02,"seed":39}}]
        }}"#
        );
        let saved = field(&paint)?.to_json();
        let replay = Grass::terrain_from_json_with_trees(
            &saved,
            Vec3::ZERO,
            vec!["tree".into()],
            |_, _| Some(0.),
        )?;
        let (turf, shrubs): (Vec<_>, Vec<_>) = replay
            .clumps()
            .partition(|c| c.mesh.as_deref() == Some("grass:0"));
        Ok((
            turf,
            shrubs,
            replay.painted_trees([0., 0.], 80.),
            replay.terrain_canopy_layers(0, 0),
        ))
    };
    let (grass, shrubs, trees, crowns) = sample(1., 1.)?;
    assert!(!grass.is_empty() && !shrubs.is_empty() && !trees.is_empty());
    let (thin, bushes, roots, cover) = sample(0.1, 1.)?;
    assert!(!thin.is_empty() && thin.len() < grass.len());
    assert_eq!((bushes, roots, cover), (shrubs, trees, crowns));
    let (lawn, bushes, roots, cover) = sample(1., 0.)?;
    assert_eq!(grass, lawn);
    assert!(bushes.is_empty() && roots.is_empty() && cover == [[0.; 2]; 2]);
    assert!(sample(0., 1.)?.0.is_empty());
    Ok(())
}

#[test]
fn dense_grass_keeps_near_cover_when_the_brush_grows_taller() -> Result<(), String> {
    let paint = r#"{
        "terrains":{"bank":{"ground":"grass","mix":[{"mesh":"grass:dense:3","weight":1}]}},
        "templates":{"rocky":[{"terrain":"bank","weight":1,"clump":[3,8]}]},
        "strokes":[{"template":"rocky","center":[0,0],"radius":10,"density":180,
                    "length":[0.33,0.55],"width":0.01,"seed":42}]
    }"#;
    let dense = field(paint)?;
    let auto = field(&paint.replace("grass:dense:3", "grass:3"))?;
    assert!(dense.clumps().count() > 3 * auto.clumps().count());
    assert!(dense.clumps().any(|c| c.height > 0.5));
    Ok(())
}
