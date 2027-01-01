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
    assert_eq!(reopened.clumps().collect::<Vec<_>>(), actual);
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
        .filter(|c| {
            let (x, z) = (c.root.x, c.root.z);
            // Closest point on the filled triangle, including its three corners.
            let (u, v) = if x.max(0.) + z.max(0.) <= 15. {
                (x.max(0.), z.max(0.))
            } else {
                let t = ((15. + x - z) * 0.5).clamp(0., 15.);
                (t, 15. - t)
            };
            (x - u).hypot(z - v) >= c.grass_radius().unwrap()
        })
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

#[test]
fn painted_trees_keep_their_roots_and_sizes_across_streaming_and_replay() -> Result<(), String> {
    let zone = genos_json::parse(
        r#"{"strokes":[{
        "center":[0,0],"radius":1,"length":[1,1],"density":225,"width":0.02,"seed":123,
        "polygon":[[-70,-70],[70,-70],[70,0],[0,0],[0,70],[-70,70]],
        "mix":[{"mesh":"tree.glb","weight":3,"scale":[7,8]},
               {"mesh":"tree.glb","weight":1,"scale":[3,4]}]
    }]}"#,
    )?;
    let ids = || vec!["tree.glb".to_owned()];
    let mut grass = Grass::terrain_from_json_with_trees(&zone, Vec3::ZERO, ids(), flat)?;
    let original = grass.painted_trees([0., 0.], 100.);
    assert_eq!(original.len(), 300);
    assert!(original
        .iter()
        .all(|tree| tree.root.x <= 0. || tree.root.z <= 0.));
    assert!(original
        .iter()
        .all(|tree| (3. ..=4.).contains(&tree.height) || (7. ..=8.).contains(&tree.height)));
    let tall = original.iter().filter(|tree| tree.height >= 7.).count();
    assert!((190..260).contains(&tall));
    assert!(grass.clumps().next().is_none());
    assert_eq!(grass.guide_count(), 0);
    grass.follow(Vec3::new(10_000., 10., -220.), flat)?;
    let local = grass.painted_trees([-35., -35.], 30.);
    let expected: Vec<_> = original
        .iter()
        .filter(|tree| (tree.root.x + 35.).hypot(tree.root.z + 35.) <= 30.)
        .cloned()
        .collect();
    assert_eq!(local, expected);
    let restored = Grass::terrain_from_json_with_trees(&grass.to_json(), Vec3::ZERO, ids(), flat)?;
    assert_eq!(restored.painted_trees([0., 0.], 100.), original);
    Ok(())
}

#[test]
fn mixed_tree_and_fern_strokes_follow_density_and_latest_paint() -> Result<(), String> {
    let mut grass = Grass::terrain(Vec3::ZERO);
    grass.set_tree_meshes(vec!["tree.glb".into()]);
    let stroke = genos_foliage::grass::Stroke {
        center: [0., 0.],
        radius: 70.,
        density: 225,
        length: [1., 1.],
        width: 0.01,
        seed: 13,
    };
    let mix = vec![("tree.glb".to_owned(), 1), ("fern.glb".to_owned(), 1)];
    grass.apply_mix(stroke, mix.clone(), flat)?;
    let original = grass.painted_trees([0., 0.], 100.);
    assert!((120..200).contains(&original.len()));
    assert!(original
        .iter()
        .all(|tree| tree.mesh.as_deref() == Some("tree.glb")));
    assert!(grass.clumps().next().is_some());
    assert!(grass
        .clumps()
        .all(|c| c.mesh.as_deref() == Some("fern.glb")));
    grass.apply_mix(
        genos_foliage::grass::Stroke {
            density: 60,
            ..stroke
        },
        mix,
        flat,
    )?;
    let sparse = grass.painted_trees([0., 0.], 100.);
    assert!((20..65).contains(&sparse.len()));
    assert!(sparse.iter().all(|tree| original.contains(tree)));
    grass.apply(
        genos_foliage::grass::Stroke {
            density: 0,
            radius: 50.,
            ..stroke
        },
        flat,
    )?;
    let remaining = grass.painted_trees([0., 0.], 100.);
    assert!(!remaining.is_empty());
    assert!(remaining
        .iter()
        .all(|tree| tree.root.x.hypot(tree.root.z) > 50.));
    grass.apply(stroke, flat)?;
    assert!(grass.painted_trees([0., 0.], 100.).is_empty());
    Ok(())
}

#[test]
fn circle_cut_removes_overhanging_tufts_in_the_next_tile() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let lawn = genos_json::parse(
        r#"{"center":[0,0],"radius":12,"length":[0.1,0.2],"density":225,"width":0.01,"seed":19}"#,
    )?;
    field.apply_json(&lawn, flat)?;
    // The cut starts at x = 0.05, just beyond the tile ending at x = 0.
    let fits = |c: &genos_foliage::grass::Clump| {
        (c.root.x - 2.05).hypot(c.root.z) >= 2. + c.grass_radius().unwrap()
    };
    assert!(field.clumps().any(|c| c.root.x < 0. && !fits(&c)));
    let cut = genos_json::parse(
        r#"{"center":[2.05,0],"radius":2,"length":[0.1,0.2],"density":0,"width":0.01,"seed":19}"#,
    )?;
    field.apply_json(&cut, flat)?;
    let kept: Vec<_> = field.clumps().collect();
    assert!(!kept.is_empty());
    for c in &kept {
        assert!(fits(c));
        assert!(c.root.x.hypot(c.root.z) + c.grass_radius().unwrap() <= 12.);
        assert!((0.09999..=0.2).contains(&c.height));
    }
    let reopened = Grass::terrain_from_json(&field.to_json(), Vec3::ZERO, flat)?;
    assert_eq!(reopened.clumps().collect::<Vec<_>>(), kept);
    Ok(())
}

#[test]
fn a_one_metre_disc_keeps_a_clump_inside_the_wind_radius() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    field.apply(
        genos_foliage::grass::Stroke {
            center: [0., 0.],
            radius: 1.,
            seed: 13,
            length: [0.25, 0.65],
            width: 0.025,
            density: 64,
        },
        flat,
    )?;
    let clumps: Vec<_> = field.clumps().collect();
    assert!(!clumps.is_empty(), "a painted disc still shows grass");
    for c in &clumps {
        let radius = c.grass_radius().unwrap_or(c.height);
        assert!(c.root.x.hypot(c.root.z) + radius <= 1. + 1.0e-4);
        assert!((0.24999..=0.65).contains(&c.height));
    }
    Ok(())
}

fn small_disc(center: [f32; 2], seed: u32) -> genos_foliage::grass::Stroke {
    genos_foliage::grass::Stroke {
        center,
        radius: 1.,
        seed,
        length: [0.25, 0.65],
        width: 0.025,
        density: 64,
    }
}

fn covers(clumps: &[genos_foliage::grass::Clump], center: [f32; 2]) -> bool {
    clumps.iter().any(|c| {
        let radius = c.grass_radius().unwrap_or(c.height);
        (c.root.x - center[0]).hypot(c.root.z - center[1]) + radius <= 1. + 1.0e-4
    })
}

#[test]
fn each_small_disc_keeps_its_own_centre_clump() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    field.apply(small_disc([2., 2.], 13), flat)?;
    field.apply(small_disc([8., 8.], 17), flat)?;
    let clumps: Vec<_> = field.clumps().collect();
    assert!(covers(&clumps, [2., 2.]), "the first small disc still shows grass");
    assert!(covers(&clumps, [8., 8.]), "the second small disc still shows grass");
    Ok(())
}

#[test]
fn a_later_patch_does_not_drop_a_small_disc_centre_clump() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    field.apply(small_disc([2., 2.], 13), flat)?;
    field.apply(
        genos_foliage::grass::Stroke {
            center: [10., 10.],
            radius: 3.,
            seed: 19,
            length: [0.1, 0.2],
            width: 0.01,
            density: 225,
        },
        flat,
    )?;
    let clumps: Vec<_> = field.clumps().collect();
    assert!(
        covers(&clumps, [2., 2.]),
        "an unrelated patch in the same tile keeps the small disc"
    );
    assert!(
        clumps.iter().any(|c| (c.root.x - 10.).hypot(c.root.z - 10.) <= 3.),
        "the later patch still places sampled clumps"
    );
    Ok(())
}
