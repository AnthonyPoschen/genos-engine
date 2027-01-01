use genos_foliage::grass::{Grass, Stroke};
use genos_math::Vec3;

fn brush() -> Stroke {
    Stroke {
        center: [0., 0.],
        radius: 32768.,
        density: 225,
        length: [1., 1.],
        width: 0.01,
        seed: 42,
    }
}

#[test]
fn distant_forest_refines_toward_the_near_ring_without_a_camera_altitude_cut() -> Result<(), String>
{
    let mut field = Grass::terrain(Vec3::ZERO);
    field.set_tree_meshes(vec!["tree.glb".into()]);
    field.apply_mix(brush(), vec![("tree.glb".into(), 1)], |_, _| None)?;
    let patches = field.canopy_patches(Vec3::ZERO, 640., 32000.);
    eprintln!("32 km forest, {} patches", patches.len());
    assert!(patches.len() < 32_000);
    assert!(patches
        .iter()
        .all(|p| p.tree && (1024. ..=32000.).contains(&p.center[0].hypot(p.center[1]))));
    assert!(patches
        .iter()
        .any(|p| p.span <= 16. && p.center[0].hypot(p.center[1]) < 1040.));
    assert!(patches.iter().any(|p| p.span >= 512.));
    assert_eq!(
        patches,
        field.canopy_patches(Vec3::new(0., 3000., 0.), 640., 32000.)
    );
    Ok(())
}

#[test]
fn mixed_canopy_tracks_paint_order_polygon_weights_and_size_through_reload() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    let ids = || vec!["tree.glb".into()];
    field.set_tree_meshes(ids());
    let stroke = Stroke {
        center: [-1152., 128.],
        radius: 128.,
        density: 180,
        ..brush()
    };
    field.apply_zone(
        stroke,
        vec![
            ("tree.glb".into(), 2),
            ("fern.glb".into(), 1),
            ("grass:1".into(), 1),
        ],
        false,
        vec![[6., 10.], [1., 2.], [1., 1.]],
        vec![[-1280., 0.], [-1024., 0.], [-1024., 256.], [-1280., 256.]],
        |_, _| None,
    )?;
    let original = field.canopy_patches(Vec3::ZERO, 640., 2048.);
    assert!(original.iter().any(|p| p.tree));
    assert!(original.iter().any(|p| !p.tree));
    for p in &original {
        let (cover, height) = if p.tree { (0.4, 8.) } else { (0.2, 1.5) };
        assert!((p.cover - cover).abs() < 1e-5 && (p.height - height).abs() < 1e-5);
    }
    field.apply_zone(
        Stroke {
            density: 0,
            ..stroke
        },
        vec![],
        false,
        vec![],
        vec![[-1280., 0.], [-1152., 0.], [-1152., 256.], [-1280., 256.]],
        |_, _| None,
    )?;
    let erased = field.canopy_patches(Vec3::ZERO, 640., 2048.);
    assert!(!erased.is_empty() && erased.iter().all(|p| p.center[0] > -1152.));
    let loaded =
        Grass::terrain_from_json_with_trees(&field.to_json(), Vec3::ZERO, ids(), |_, _| None)?;
    assert_eq!(erased, loaded.canopy_patches(Vec3::ZERO, 640., 2048.));
    field.apply_mix(
        Stroke {
            radius: 256.,
            ..stroke
        },
        vec![("grass:3".into(), 1)],
        |_, _| None,
    )?;
    assert_eq!(field.canopy_patches(Vec3::ZERO, 640., 2048.), []);
    Ok(())
}

#[test]
fn shrubs_handover_before_trees_and_obey_the_horizon() -> Result<(), String> {
    let mut field = Grass::default();
    let stroke = Stroke {
        center: [780., 0.],
        radius: 48.,
        density: 1,
        ..brush()
    };
    field.apply_mix(stroke, vec![("fern.glb".into(), 1)], |_, _| Some(0.))?;
    assert_eq!(field.canopy_patches(Vec3::ZERO, 640., 700.), []);
    let shrubs = field.canopy_patches(Vec3::ZERO, 640., 900.);
    assert!(shrubs.iter().any(|p| !p.tree && p.cover > 0.));
    field.set_tree_meshes(vec!["fern.glb".into()]);
    assert_eq!(field.canopy_patches(Vec3::ZERO, 640., 900.), []);
    Ok(())
}

#[test]
fn zoom_recovers_grass_fans_and_finer_canopy_from_the_same_paint() -> Result<(), String> {
    let mut field = Grass::terrain(Vec3::ZERO);
    field.set_tree_meshes(vec!["tree.glb".into()]);
    field.apply_mix(
        Stroke {
            center: [1800., 0.],
            radius: 550.,
            length: [0.12, 0.22],
            ..brush()
        },
        vec![("tree.glb".into(), 1), ("grass:1".into(), 2)],
        |_, _| Some(0.),
    )?;
    let coarse = field.canopy_patches(Vec3::ZERO, 320., 4000.);
    let fine = field.canopy_patches(Vec3::ZERO, 1280., 4000.);
    assert!(!coarse.is_empty() && fine.len() > coarse.len());
    let fans = field.clumps_for_view(320.).collect::<Vec<_>>();
    assert!(!fans.is_empty() && field.clumps_for_view(1280.).count() > fans.len());
    assert!(field.clumps_for_view(320.).eq(fans));
    Ok(())
}
