use genos_foliage::{
    grass::{Grass, Stroke, MAX_RESIDENT_ROOTS},
    Wind,
};
use genos_math::Vec3;
const FIELD: Stroke = Stroke {
    center: [0., 0.],
    radius: 12_000.,
    density: 240,
    length: [0.18, 0.47],
    width: 0.028,
    seed: 53,
};

#[test]
fn a_helicopter_descends_through_coarse_grass_before_physics_starts() -> Result<(), String> {
    let flat = |_, _| Some(0.);
    let mut grass = Grass::landscape(Vec3::Y * 2400.);
    grass.apply(FIELD, flat)?;
    assert_eq!(grass.root_count(), 0);
    let mut counts = Vec::new();
    for height in [1200., 450., 90., 18., 5., 1.] {
        grass.follow(Vec3::Y * height, flat)?;
        assert!(grass.root_count() > 0 && grass.root_count() < MAX_RESIDENT_ROOTS);
        grass.step(0.1, 0., &Wind::new(Vec3::X * 6., 0.2, 0), &[]);
        for batch in grass.batches() {
            assert_eq!(batch.offsets()[0].x > 0., batch.simulated());
        }
        counts.push(grass.guide_count());
    }
    assert_eq!(counts[..3], [0; 3]);
    assert!(counts[3] > 0 && counts[3] < counts[4] && counts[4] < counts[5]);
    Ok(())
}

#[test]
fn crossing_sixteen_kilometres_reuses_stationary_patches_and_preserves_erased_areas(
) -> Result<(), String> {
    let west = Vec3::new(-7990., 1., 0.);
    let east = Vec3::new(7990., 1., 0.);
    let flat = |_, _| Some(0.);
    let mut grass = Grass::landscape(west);
    grass.apply(FIELD, flat)?;
    let old = grass
        .batches()
        .find(|p| p.spacing() == 1)
        .ok_or("no near patches")?
        .shared_roots()
        .clone();
    let queries = std::cell::Cell::new(0);
    assert!(!grass.follow(west + Vec3::X * 0.01, |_, _| {
        queries.set(queries.get() + 1);
        Some(0.)
    })?);
    assert_eq!(queries.get(), 0);
    grass.apply(
        Stroke {
            center: [east.x, 0.],
            density: 0,
            radius: 2.,
            ..FIELD
        },
        flat,
    )?;
    assert!(grass
        .batches()
        .any(|p| std::sync::Arc::ptr_eq(p.shared_roots(), &old)));
    grass.follow(east, flat)?;
    assert!(grass
        .batches()
        .flat_map(genos_foliage::strand::Batch::roots)
        .all(|r| (r.position.x - east.x).hypot(r.position.z) > 2.));
    let loaded = Grass::landscape_from_json(&grass.to_json(), east, flat)?;
    assert_eq!(loaded.root_count(), grass.root_count());
    grass.follow(west, flat)?;
    assert_eq!(
        grass.batches().next().ok_or("missing roots")?.roots(),
        old.as_ref()
    );
    Ok(())
}

#[test]
fn waist_high_grass_grows_in_mixed_bunches_within_the_brush_length_range() -> Result<(), String> {
    use genos_foliage::grass::meadow::{stand, Species};
    let eye = Vec3::new(5400., 1.7, -5400.);
    let paint = Stroke {
        length: [0.75, 1.25],
        seed: 733,
        density: 225,
        ..FIELD
    };
    let mut field = Grass::landscape(eye);
    field.apply(paint, |_, _| Some(0.))?;
    let mut counts = [0_u32; 3];
    let mut close = 0;
    for batch in field.batches().filter(|b| b.spacing() == 1) {
        for (i, root) in batch.roots().iter().enumerate() {
            assert!((paint.length[0]..=paint.length[1]).contains(&root.length));
            let species = match stand(root.position).0 {
                Species::Fescue => 0,
                Species::Ryegrass => 1,
                Species::WildOat => 2,
            };
            counts[species] += 1;
            if batch.roots().iter().enumerate().any(|(j, other)| {
                i != j && (root.position - other.position).length_squared() < 0.02 * 0.02
            }) {
                close += 1;
            }
        }
    }
    let total = counts.iter().sum::<u32>();
    assert!(
        counts.iter().all(|n| 12 * n > total),
        "species counts {counts:?}"
    );
    // Uniform random scatter at 225/m² gives about 25% of roots a
    // neighbour within 2 cm. Bunches have substantially more close pairs.
    assert!(
        close * 5 > total * 2,
        "{close} of {total} blades are paired"
    );
    Ok(())
}

#[test]
fn distant_clumps_follow_the_hill_and_keep_the_erased_path_clear() -> Result<(), String> {
    let mut field = Grass::landscape(Vec3::Y * 60.);
    let ground = |x: f32, z: f32| Some(x * 0.25 - z * 0.125);
    field.apply(FIELD, ground)?;
    let path = Stroke {
        center: [101., 93.],
        radius: 35.,
        density: 0,
        ..FIELD
    };
    field.apply(path, ground)?;
    let mut wide = 0;
    for batch in field.batches().filter(|b| b.spacing() >= 32) {
        assert_eq!(batch.roots().len(), batch.footprints().len());
        for (root, fan) in batch.roots().iter().zip(batch.footprints()) {
            let dx = root.position.x - path.center[0];
            let dz = root.position.z - path.center[1];
            assert!(dx.hypot(dz) + 0.001 >= fan.radius + path.radius);
            if fan.radius > 3. {
                assert!((fan.slope[0] - 0.25).abs() < 0.001);
                assert!((fan.slope[1] + 0.125).abs() < 0.001);
                wide += 1;
            }
        }
    }
    assert!(wide > 1000, "only {wide} wide clumps on the hill");
    Ok(())
}

#[test]
fn a_distant_brush_can_still_paint_and_erase_the_local_window() -> Result<(), String> {
    let eye = Vec3::new(-2000., 1., -3000.);
    let mut grass = Grass::landscape(eye);
    let flat = |_, _| Some(0.);
    // Both centres are beyond the finest grid. The second disc erases
    // the eastern half of the patch window, including its centre line.
    let paint = Stroke { center: [eye.x - 100., eye.z], radius: 120., ..FIELD };
    grass.apply(paint, flat)?;
    let near = |field: &Grass| {
        field.batches().filter(|b| b.spacing() == 1)
            .flat_map(genos_foliage::strand::Batch::roots)
            .map(|r| r.position).collect::<Vec<_>>()
    };
    let mut expected = near(&grass);
    let erase = Stroke {
        center: [eye.x + 100., eye.z], radius: 100., density: 0, ..FIELD
    };
    let before = expected.len();
    expected.retain(|p| (p.x - erase.center[0]).powi(2) + (p.z - erase.center[1]).powi(2) > erase.radius.powi(2));
    assert!(!expected.is_empty() && expected.len() < before);
    grass.apply(erase, flat)?;
    assert_eq!(near(&grass), expected);
    Ok(())
}

#[test]
fn distant_ground_changes_preserve_local_roots_and_match_a_full_projection() -> Result<(), String> {
    let mut grass = Grass::landscape(Vec3::Y);
    grass.apply(FIELD, |_, _| Some(0.))?;
    let near = grass.batches().find(|b| b.spacing() == 1).ok_or("no local roots")?
        .shared_roots().clone();
    let mut reference = grass.clone();
    let ground = |x: f32, _: f32| Some(if x >= 512. { 1. } else { 0. });
    reference.reproject(ground)?;
    assert!(grass.reproject_changed(ground, |_, hi| hi[0] >= 512.)?);
    assert!(grass.batches().any(|b| std::sync::Arc::ptr_eq(b.shared_roots(), &near)));
    let positions = |g: &Grass| g.batches().flat_map(|b| b.roots().iter().map(|r| r.position)).collect::<Vec<_>>();
    assert_eq!(positions(&grass), positions(&reference));
    Ok(())
}

#[test]
fn a_distant_airstrip_reloads_grass_at_the_camera() -> Result<(), String> {
    let eye = Vec3::new(-80_000., 24., 73_200.);
    let lawn = Stroke {
        center: [eye.x, eye.z],
        radius: 4.,
        ..FIELD
    };
    let flat = |_, _| Some(22.);
    let mut grass = Grass::landscape(Vec3::ZERO);
    grass.apply(lawn, flat)?;
    let loaded = Grass::landscape_from_json(&grass.to_json(), eye, flat)?;
    assert!(loaded.root_count() > 0);
    assert!(Grass::from_json(&grass.to_json(), flat).is_err());
    Ok(())
}

#[test]
fn visible_grass_keeps_its_roots_while_tiles_stream_and_erase() -> Result<(), String> {
    let mut field = Grass::landscape(Vec3::ZERO);
    let flat = |_, _| Some(2.);
    let meadow = Stroke { radius: 3000., length: [0.75, 1.25], ..FIELD };
    field.apply(meadow, flat)?;
    let local = |g: &Grass| g.clumps().filter(|c| c.root.x.hypot(c.root.z) < 10.).collect::<Vec<_>>();
    let before = local(&field);
    assert!(!before.is_empty());
    assert!(field.clumps().any(|c| c.variant / 8 == 1 && c.root.x > 200.));
    assert!(field.clumps().any(|c| c.variant / 8 == 2 && c.root.x > 2000.));
    let revision = field.clump_revision();
    field.follow(Vec3::X * 1.4, flat)?;
    assert_eq!(field.clump_revision(), revision);
    field.follow(Vec3::X * 19., flat)?;
    assert_eq!(local(&field), before);
    field.apply(Stroke { density: 0, radius: 10., ..meadow }, flat)?;
    assert!(local(&field).is_empty());
    assert!(field.clumps().next().is_some());
    Ok(())
}

#[test]
fn short_lawns_feather_dense_local_bundles_without_moving_the_roots() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let flat = |_, _| Some(0.);
    field.apply(Stroke { length: [0.1, 0.2], ..FIELD }, flat)?;
    let density = |lo: f32, hi: f32| {
        let count = field.clumps().filter(|c| {
            let r = (c.root.x - 1.).hypot(c.root.z - 1.);
            (lo..hi).contains(&r)
        }).count();
        genos_math::f32_from_f64(f64::from(u32::try_from(count).unwrap())) / (std::f32::consts::PI * (hi * hi - lo * lo))
    };
    assert!((16. ..20.).contains(&density(0., 9.)));
    assert!((16. ..20.).contains(&density(13., 21.)));
    assert!((6. ..14.).contains(&density(32., 36.)));
    assert!((1.8 ..2.2).contains(&density(44., 45.)));
    let local = |f: &Grass| f.clumps().filter(|c| c.root.x.hypot(c.root.z) < 4.).collect::<Vec<_>>();
    let before = local(&field);
    field.follow(Vec3::X * 4.5, flat)?;
    assert_eq!(local(&field), before);
    field.apply(Stroke { radius: 4., density: 0, ..FIELD }, flat)?;
    assert!(local(&field).is_empty());
    Ok(())
}
