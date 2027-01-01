use genos_foliage::grass::{parse_mix, Grass, Stroke};
use genos_math::Vec3;

const LAWN: Stroke = Stroke {
    center: [0., 0.],
    radius: 32.,
    density: 110,
    length: [0.12, 0.19],
    width: 0.02,
    seed: 943,
};
fn flat(_: f32, _: f32) -> Option<f32> {
    Some(0.)
}

#[test]
fn weighted_strokes_replay_after_travel_and_reloading() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let mix = vec![("flora/coast.glb".to_owned(), 3), ("tuft-02".to_owned(), 1)];
    field.apply_mix(LAWN, mix.clone(), flat)?;
    assert_eq!(field.mix(0), mix);
    assert!(field.mix(1).is_empty());
    assert_eq!(
        field.mesh_ids().collect::<Vec<_>>(),
        ["flora/coast.glb", "tuft-02"]
    );
    let plants = field.clumps().collect::<Vec<_>>();
    let common = plants
        .iter()
        .filter(|c| c.mesh.as_deref() == Some("flora/coast.glb"))
        .count();
    assert!(common * 100 > plants.len() * 72 && common * 100 < plants.len() * 78);
    field.follow(Vec3::X * 5000., flat)?;
    assert_eq!(field.clumps().collect::<Vec<_>>(), plants);
    field.follow(Vec3::ZERO, flat)?;
    assert_eq!(field.clumps().collect::<Vec<_>>(), plants);
    let file = field.to_json();
    let replay = Grass::terrain_from_json(&file, Vec3::ZERO, flat)?;
    assert_eq!(replay.to_json(), file);
    assert_eq!(replay.clumps().collect::<Vec<_>>(), plants);
    let mut local = Grass::default();
    local.apply_mix(Stroke { radius: 1., ..LAWN }, mix.clone(), flat)?;
    assert_eq!(Grass::from_json(&local.to_json(), flat)?.mix(0), mix);
    Ok(())
}

#[test]
fn ordinary_and_mixed_density_change_the_same_positions() -> Result<(), String> {
    let mut plain = Grass::terrain(Vec3::ZERO);
    let mut mixed = Grass::terrain(Vec3::ZERO);
    for density in [55, 110, 0] {
        let stroke = Stroke { density, ..LAWN };
        let previous = plain.clumps().count();
        plain.apply(stroke, flat)?;
        mixed.apply_mix(stroke, vec![("grass".into(), 1)], flat)?;
        assert!(plain.clumps().all(|c| c.mesh.is_none()));
        assert!(plain
            .clumps()
            .map(|c| c.root)
            .eq(mixed.clumps().map(|c| c.root)));
        let count = plain.clumps().count();
        match density {
            55 => assert!(count > 0),
            110 => assert!(count * 10 > previous * 19 && count * 10 < previous * 21),
            _ => assert_eq!(count, 0),
        }
    }
    Ok(())
}

#[test]
fn invalid_mixes_leave_the_previous_paint_intact() -> Result<(), String> {
    for weight in ["0", "-1", "0.25", "4294967296", "null"] {
        let s = format!(r#"{{"mix":[{{"mesh":"x","weight":{weight}}}]}}"#);
        assert!(parse_mix(&genos_json::parse(&s)?).is_err());
    }
    let mut field = Grass::terrain(Vec3::ZERO);
    let old = field.to_json();
    for bad in [(" ".into(), 5), ("tuft".into(), 0)] {
        assert!(field.apply_mix(LAWN, vec![bad], flat).is_err());
        assert_eq!(field.to_json(), old);
    }
    Ok(())
}

#[test]
fn litter_survives_static_and_terrain_replay_and_does_not_spread() -> Result<(), String> {
    let mut grass = Grass::default();
    let brush = Stroke { radius: 1., ..LAWN };
    let mix = vec![("fern.glb".into(), 1)];
    grass.apply_ground(brush, mix.clone(), true, flat)?;
    grass.apply(
        Stroke {
            center: [4., 4.],
            ..brush
        },
        flat,
    )?;
    let saved = grass.to_json();
    for replay in [
        Grass::from_json(&saved, flat)?,
        Grass::terrain_from_json(&saved, Vec3::ZERO, flat)?,
    ] {
        assert!(replay.is_litter(0));
        assert!(!replay.is_litter(1));
        assert_eq!(replay.mix(0), mix);
        assert_eq!(replay.to_json(), saved);
    }
    assert!(
        genos_foliage::grass::parse_litter(&genos_json::parse(r#"{"ground":"typo"}"#)?).is_err()
    );
    Ok(())
}

#[test]
fn airborne_grass_updates_wind_without_contact_guides() -> Result<(), String> {
    let mut grass = Grass::terrain(Vec3::Y * 200.);
    grass.apply(LAWN, flat)?;
    assert!(grass.batches().next().is_none());
    assert!(grass.clumps().next().is_some());
    let wind = genos_foliage::Wind::new(Vec3::X * 4., 0.3, 1);
    grass.step_with_trees(0.1, 3., &wind, &[], []);
    let (air, time) = grass.air();
    assert_eq!(air.velocity, wind.velocity);
    assert_eq!(time, 3.);
    Ok(())
}

#[test]
fn shrubs_on_streamed_ground_keep_their_roots_until_repainted() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let zone = Stroke { radius: 6., ..LAWN };
    field.apply_mix(zone, vec![("bush.glb".into(), 1)], flat)?;
    let original: Vec<_> = field.clumps().collect();
    assert!(!original.is_empty());
    field.follow(Vec3::new(2000., 600., 0.), flat)?;
    assert!(field.clumps_for_view(50.).eq(original.iter().cloned()));
    field.reproject_changed(|_, _| None, |lo, _| lo[0] < 0.)?;
    assert!(field
        .clumps()
        .eq(original.iter().filter(|c| c.root.x >= 0.).cloned()));
    field.reproject_changed(flat, |lo, _| lo[0] < 0.)?;
    assert!(field.clumps_for_view(5000.).eq(original.iter().cloned()));
    field.apply(
        Stroke {
            radius: 3.,
            density: 0,
            ..zone
        },
        flat,
    )?;
    let kept: Vec<_> = original
        .into_iter()
        .filter(|c| c.root.x.hypot(c.root.z) > 3.)
        .collect();
    assert!(!kept.is_empty());
    assert!(field.clumps().eq(kept.iter().cloned()));
    let replay = Grass::terrain_from_json(&field.to_json(), Vec3::ZERO, flat)?;
    assert!(replay.clumps().eq(kept));
    Ok(())
}
