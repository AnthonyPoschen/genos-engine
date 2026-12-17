use genos_foliage::grass::{Grass, Stroke};
use genos_foliage::strand::{Batch, Root};
use genos_foliage::Wind;
use genos_json::{encode, parse};
use genos_math::Vec3;
use genos_terrain::{pack, Terrain, Tile};
use std::{fs, sync::Arc};

const BRUSH: Stroke = Stroke {
    center: [-1.5, 1.5],
    radius: 1.4,
    density: 128,
    length: [0.25, 0.55],
    width: 0.02,
    seed: u32::MAX,
};

fn roots(grass: &Grass) -> Vec<Root> {
    grass.batches().flat_map(Batch::roots).copied().collect()
}

fn slope() -> Result<Tile, Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-grass-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let raw = dir.join("slope.r16");
    let packed = dir.join("slope.terrain");
    let samples: Vec<_> = (0..=256_u16)
        .flat_map(|z| (0..=256_u16).flat_map(move |x| (x + 2 * z).to_le_bytes()))
        .collect();
    fs::write(&raw, samples)?;
    pack(&raw, &packed, [-1, 0], [1, 1], [0.0, 65535.0])?;
    let tile = Terrain::open(&packed)?.load_cell([-1, 0])?;
    fs::remove_dir_all(dir)?;
    Ok(tile)
}

#[test]
fn paint_and_erase_replay_exactly_on_a_sloped_world_cell() -> Result<(), Box<dyn std::error::Error>>
{
    let tile = slope()?;
    let ground = |x: f32, z| tile.height_at(x + 256.0, z);
    let mut grass = Grass::default();
    grass.apply(BRUSH, ground)?;
    let painted = roots(&grass);
    let distance = |p: Vec3| (p.x + 1.5).hypot(p.z - 1.5);
    assert!(painted.len() > 600);
    for root in &painted {
        let p = root.position;
        assert!(distance(p) <= 1.4);
        assert!((p.y - (p.x + 256.0 + 2.0 * p.z)).abs() < 1e-4);
        assert!((0.25..=0.55).contains(&root.length));
        assert!((root.width - 0.02).abs() < 1e-6);
    }
    grass.apply(BRUSH, ground)?;
    assert_eq!(roots(&grass), painted);
    let erase = Stroke {
        radius: 0.8,
        density: 0,
        ..BRUSH
    };
    grass.apply(erase, ground)?;
    let outside: Vec<_> = painted
        .iter()
        .copied()
        .filter(|r| distance(r.position) > 0.8)
        .collect();
    assert!(outside.len() < painted.len());
    assert_eq!(roots(&grass), outside);
    let text = encode(&grass.to_json());
    let replay = Grass::from_json(&parse(&text)?, ground)?;
    assert_eq!(replay.strokes(), &[BRUSH, BRUSH, erase]);
    assert_eq!(roots(&replay), outside);
    Ok(())
}

#[test]
fn more_density_extends_the_same_seeded_distribution_in_one_square_meter() -> Result<(), String> {
    let square = |x, z| ((-2.0..-1.0).contains(&x) && (1.0..2.0).contains(&z)).then_some(3.0);
    let mut grass = Grass::default();
    grass.apply(BRUSH, square)?;
    let thin = roots(&grass);
    assert_eq!(thin.len(), 128);
    grass.apply(
        Stroke {
            density: 10_000,
            ..BRUSH
        },
        square,
    )?;
    assert_eq!(grass.root_count(), 10_000);
    assert_eq!(grass.batches().len(), 1);
    assert!(roots(&grass).starts_with(&thin));
    grass.apply(Stroke { seed: 8, ..BRUSH }, square)?;
    assert_ne!(roots(&grass), thin);
    Ok(())
}

#[test]
fn loading_ground_preserves_the_roots_and_springs_of_resident_patches() -> Result<(), String> {
    let mut grass = Grass::default();
    grass.apply(BRUSH, |x, _| (x < -1.0).then_some(0.0))?;
    let partial = grass.root_count();
    let batch = grass
        .batches()
        .next()
        .ok_or("expected grass on the west side")?;
    let original = Arc::clone(batch.shared_roots());
    let corners = batch.corners();
    grass.step(0.2, 0.0, &Wind::new(Vec3::X * 4.0, 0.4, 3), &[]);
    let bend = grass.batches().next().ok_or("missing grass")?.offsets();
    assert!(bend[0].x > 0.1);
    grass.reproject(|_, _| Some(0.0))?;
    assert!(grass.root_count() > partial);
    let west = grass
        .batches()
        .find(|b| b.corners() == corners)
        .ok_or("lost west patch")?;
    assert!(Arc::ptr_eq(west.shared_roots(), &original));
    assert_eq!(west.offsets(), bend);
    let full = roots(&grass);
    grass.reproject(|_, _| None)?;
    assert_eq!(grass.batches().len(), 0);
    grass.reproject(|_, _| Some(0.0))?;
    assert_eq!(roots(&grass), full);
    Ok(())
}

#[test]
fn invalid_edits_leave_the_brush_history_and_roots_intact() -> Result<(), String> {
    let mut grass = Grass::default();
    let ground = |_, _| Some(0.0);
    grass.apply(BRUSH, ground)?;
    let before = roots(&grass);
    for stroke in [
        Stroke {
            length: [0.7, 0.1],
            ..BRUSH
        },
        Stroke {
            radius: f32::NAN,
            ..BRUSH
        },
        Stroke {
            density: u32::MAX,
            ..BRUSH
        },
        Stroke {
            center: [f32::INFINITY, 0.0],
            ..BRUSH
        },
    ] {
        assert!(grass.apply(stroke, ground).is_err());
    }
    assert_eq!(grass.strokes(), &[BRUSH]);
    assert_eq!(roots(&grass), before);
    let invalid = parse(
        r#"{"center":[0,0],"radius":1,"density":-1,"length":[0.1,0.2],"width":0.01,"seed":1}"#,
    )?;
    assert!(Stroke::from_json(&invalid).is_err());
    Ok(())
}

#[test]
fn the_limit_rejects_a_dense_patch_even_before_terrain_loads() -> Result<(), String> {
    let mut grass = Grass::default();
    grass.apply(BRUSH, |_, _| Some(0.0))?;
    let before = roots(&grass);
    let dense = Stroke {
        center: [2.5, 2.5],
        radius: 0.45,
        density: 500_000,
        ..BRUSH
    };
    let queries = std::cell::Cell::new(0);
    let ground = |_, _| {
        queries.set(queries.get() + 1);
        Some(0.0)
    };
    assert!(grass.apply(dense, ground).is_err());
    assert!(queries.get() <= 100_001 - before.len());
    assert_eq!(grass.strokes(), &[BRUSH]);
    assert_eq!(roots(&grass), before);
    assert!(grass.apply(dense, |_, _| None).is_err());
    assert_eq!(grass.strokes(), &[BRUSH]);
    grass.reproject(|_, _| Some(0.0))?;
    assert_eq!(roots(&grass), before);
    Ok(())
}

#[test]
fn offscreen_paint_counts_toward_the_budget_until_erased() -> Result<(), String> {
    let mut grass = Grass::default();
    let west = Stroke {
        density: 10_000,
        ..BRUSH
    };
    let east = Stroke {
        center: [2.5, 1.5],
        ..west
    };
    grass.apply(west, |_, _| None)?;
    assert_eq!(grass.root_count(), 0);
    assert!(grass.apply(east, |_, _| Some(0.0)).is_err());
    assert_eq!(grass.strokes(), &[west]);
    grass.apply(Stroke { density: 0, ..west }, |_, _| None)?;
    grass.apply(east, |_, _| None)?;
    grass.reproject(|_, _| Some(0.0))?;
    assert!(grass.root_count() > 50_000);
    assert!(grass
        .batches()
        .flat_map(Batch::roots)
        .all(|r| r.position.x > 0.0));
    Ok(())
}

#[test]
fn terrain_reload_only_samples_the_surviving_paint() -> Result<(), String> {
    let mut grass = Grass::default();
    for density in [512, 0, 256, 128] {
        grass.apply(Stroke { density, ..BRUSH }, |_, _| None)?;
    }
    let queries = std::cell::Cell::new(0);
    grass.reproject(|_, _| {
        queries.set(queries.get() + 1);
        Some(0.0)
    })?;
    assert!(grass.root_count() > 600);
    assert!(queries.get() <= grass.root_count() + grass.batches().len() * 4);
    Ok(())
}

#[test]
fn fallen_wood_holds_grass_down_until_removed() -> Result<(), String> {
    use genos_foliage::tree::Tree;
    let mut tree = Tree::new(Vec3::ZERO, 4.8, 37);
    let trunk = tree.segments()[0];
    assert_eq!(tree.hit(trunk.end * 0.5, Vec3::X * 160.0), Some(0));
    let calm = Wind::default();
    for i in 0..10_u16 {
        tree.step(1.0, f32::from(i), &calm, &[]);
    }
    let wood = tree.fallen_contacts().next().ok_or("no wood")?;
    let mut grass = Grass::default();
    grass.apply(
        Stroke {
            center: [wood.center.x, wood.center.z],
            radius: 3.0,
            ..BRUSH
        },
        |_, _| Some(0.0),
    )?;
    let bend = |field: &Grass| {
        field
            .batches()
            .flat_map(Batch::offsets)
            .map(Vec3::length)
            .fold(0.0, f32::max)
    };
    grass.step_with_trees(1.0, 10.0, &calm, &[], [&tree]);
    assert!(bend(&grass) > 0.01);
    grass.step_with_trees(1.0, 11.0, &calm, &[], []);
    assert!(bend(&grass) < 0.001);
    Ok(())
}
