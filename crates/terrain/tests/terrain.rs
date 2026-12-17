use genos_terrain::{pack, pack_with_albedo, Terrain};
use std::fs::{self, File};
use std::path::PathBuf;

type Test = Result<(), Box<dyn std::error::Error>>;

struct Grid {
    raw: PathBuf,
    packed: PathBuf,
}

impl Grid {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("genos-terrain-{}-{name}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(Self {
            raw: dir.join("grid.r16"),
            packed: dir.join("grid.terrain"),
        })
    }
}

impl Drop for Grid {
    fn drop(&mut self) {
        if let Some(dir) = self.raw.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

#[test]
fn cells_share_borders_and_keep_the_outermost_sample() -> Test {
    let grid = Grid::new("borders")?;
    let samples: Vec<_> = (0..=512_u16)
        .flat_map(|z| (0..=768_u16).flat_map(move |x| (x + 10 * z).to_le_bytes()))
        .collect();
    fs::write(&grid.raw, samples)?;
    pack(&grid.raw, &grid.packed, [-2, -1], [3, 2], [0.0, 65535.0])?;

    let terrain = Terrain::open(&grid.packed)?;
    assert_eq!(terrain.origin(), [-2, -1]);
    assert_eq!(terrain.cells(), [3, 2]);
    assert_eq!(terrain.offset([-2, -1]), Some(64));
    assert_eq!(terrain.offset([0, 0]), Some(660_554));
    assert!(terrain.contains([0, 0]));
    for outside in [[-3, 0], [0, -2], [1, 0], [0, 1], [i32::MAX, i32::MIN]] {
        assert!(!terrain.contains(outside));
        assert!(terrain.load_cell(outside).is_err());
    }

    let corner = terrain.load_cell([0, 0])?;
    assert_eq!(corner.albedo(0, 0), None);
    let west = terrain.load_cell([-1, 0])?;
    let north = terrain.load_cell([0, -1])?;
    for i in 0..=256 {
        assert_eq!(west.height(256, i).to_bits(), corner.height(0, i).to_bits());
        assert_eq!(
            north.height(i, 256).to_bits(),
            corner.height(i, 0).to_bits()
        );
    }
    assert!((corner.height(256, 256) - 5888.0).abs() < 0.001);
    assert!(
        (corner
            .height_at(1.5, 2.75)
            .ok_or("missing interior sample")?
            - 3101.0)
            .abs()
            < 0.001
    );
    assert_eq!(
        corner.height_at(256.0, 256.0),
        Some(corner.height(256, 256))
    );
    for [x, z] in [
        [-0.01, 12.0],
        [0.0, 256.1],
        [f32::NAN, 0.0],
        [0.0, f32::INFINITY],
    ] {
        assert_eq!(corner.height_at(x, z), None);
    }
    Ok(())
}

#[test]
fn each_read_needs_only_the_requested_cell() -> Test {
    let grid = Grid::new("seek")?;
    File::create(&grid.raw)?.set_len(513 * 257 * 2)?;
    pack(&grid.raw, &grid.packed, [0; 2], [2, 1], [-10.0, 20.0])?;
    let terrain = Terrain::open(&grid.packed)?;
    File::options()
        .write(true)
        .open(&grid.packed)?
        .set_len(64 + 132_098)?;
    assert_eq!(terrain.load_cell([0, 0])?.height_at(0.0, 0.0), Some(-10.0));
    assert!(terrain.load_cell([1, 0]).is_err());
    Ok(())
}

#[test]
fn malformed_metadata_and_wrong_lengths_fail_at_open() -> Test {
    let grid = Grid::new("malformed")?;
    File::create(&grid.raw)?.set_len(257 * 257 * 2)?;
    pack(&grid.raw, &grid.packed, [0; 2], [1; 2], [0.0, 100.0])?;
    let data = fs::read(&grid.packed)?;
    for (offset, value, expected) in [
        (0, 0, "magic"),
        (8, 2, "version"),
        (12, 65, "payload offset"),
        (24, 0, "positive"),
        (32, 128, "cell size"),
        (36, 0, "spacing"),
        (40, f32::NAN.to_bits(), "height range"),
        (44, 0, "height range"),
        (48, 2, "encoding"),
        (52, 0, "stride"),
        (56, 3, "albedo encoding"),
        (60, 1, "reserved"),
    ] {
        let mut invalid = data.clone();
        invalid[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        fs::write(&grid.packed, invalid)?;
        let error = Terrain::open(&grid.packed)
            .err()
            .ok_or("accepted invalid header")?;
        assert!(
            error.contains(expected),
            "{expected} at byte {offset}, got {error}"
        );
    }
    fs::write(&grid.packed, &data)?;
    for size in [data.len() + 1, data.len() - 1, 63] {
        File::options()
            .write(true)
            .open(&grid.packed)?
            .set_len(size.try_into()?)?;
        assert!(Terrain::open(&grid.packed).is_err());
    }
    Ok(())
}

#[test]
fn invalid_input_and_overflow_leave_the_output_untouched() -> Test {
    let grid = Grid::new("invalid-input")?;
    File::create(&grid.raw)?.set_len(257 * 257 * 2 - 1)?;
    for (origin, cells, expected) in [
        ([0; 2], [1; 2], "expected 132098"),
        ([i32::MAX; 2], [2; 2], "overflow i32"),
        ([i32::MIN; 2], [u32::MAX; 2], "overflows u64"),
    ] {
        let error = pack(&grid.raw, &grid.packed, origin, cells, [0.0, 1.0])
            .err()
            .ok_or("accepted invalid source")?;
        assert!(error.contains(expected), "{error}");
        assert!(!grid.packed.exists());
    }
    fs::write(&grid.packed, b"keep")?;
    File::create(&grid.raw)?.set_len(257 * 257 * 2)?;
    assert!(pack(&grid.raw, &grid.packed, [0; 2], [1; 2], [0.0, 1.0]).is_err());
    assert_eq!(fs::read(&grid.packed)?, b"keep");
    Ok(())
}

#[test]
fn albedo_follows_height_samples_and_repeats_the_same_border() -> Test {
    let grid = Grid::new("albedo")?;
    let rgb = grid.raw.with_extension("rgb");
    File::create(&grid.raw)?.set_len(513 * 257 * 2)?;
    let build = || pack_with_albedo(&grid.raw, &rgb, &grid.packed, [-1, 0], [2, 1], [1.0, 100.0]);
    File::create(&rgb)?.set_len(513 * 257 * 3 - 1)?;
    let error = build().err().ok_or("accepted short albedo plane")?;
    assert!(error.contains("expected 395523"), "{error}");
    assert!(!grid.packed.exists());

    let colors: Vec<_> = (0..=256_u16)
        .flat_map(|z| {
            (0..=512_u16)
                .flat_map(move |x| [x.to_le_bytes()[0], x.to_le_bytes()[1], z.to_le_bytes()[0]])
        })
        .collect();
    fs::write(&rgb, colors)?;
    build()?;
    let terrain = Terrain::open(&grid.packed)?;
    assert_eq!(terrain.cell_bytes(), 330_245);
    let left = terrain.load_cell([-1, 0])?;
    let right = terrain.load_cell([0, 0])?;
    assert_eq!(right.height_at(0.0, 33.0), Some(1.0));
    assert_eq!(left.albedo(256, 33), Some([0, 1, 33]));
    assert_eq!(left.albedo(256, 33), right.albedo(0, 33));
    assert_eq!(right.albedo_at(1.5, 22.1), Some([2, 1, 22]));
    assert_eq!(right.albedo(256, 256), Some([0, 2, 0]));
    assert_eq!(right.albedo(257, 0), None);
    Ok(())
}

#[test]
fn a_flight_over_an_inset_refines_in_stages_and_holds_through_jitter() -> Test {
    let grid = Grid::new("flight")?;
    File::create(&grid.raw)?.set_len(1025 * 1025 * 2)?;
    pack(&grid.raw, &grid.packed, [-4, -4], [4, 4], [0., 10.])?;
    let data = Terrain::open(&grid.packed)?;
    // 64 m square with its top at 110 m. Approach over the north-west cell.
    let lod = genos_terrain::InsetLod::new(&data, 1., 100.)?;
    let eye = |above: f32| [-56., 110. + above, -56.];
    let cell = [0, 0];
    let mut held = 0;
    for (height, expected) in [
        (220., 8),
        (95., 4),
        (47., 2),
        (25., 2),
        (23., 1),
        (25., 1),
        (24., 1),
        (27., 2),
        (55., 4),
        (108., 8),
    ] {
        held = lod.step(eye(height), cell, held);
        assert_eq!(held, expected, "height {height}");
    }
    for (step, end) in [(1, 24.), (2, 48.), (4, 96.), (8, 230.4)] {
        let weight = |t: f32| lod.blend(eye(t * end), cell, step);
        assert!(weight(0.65) <= f32::EPSILON);
        assert!((0.4..0.6).contains(&weight(0.825)));
        assert!(weight(1.) >= 1. - f32::EPSILON);
    }
    assert_eq!(lod.step(eye(1.), [3, 3], 0), 4);
    assert!(lod.visible(eye(230.), false));
    assert!(!lod.visible(eye(240.), false));
    assert!(lod.visible(eye(240.), true));
    assert!(!lod.visible(eye(256.), true));
    Ok(())
}
