use super::*;
use std::fs;

#[test]
fn reshape_zone_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-flora-ui-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    let source = Path::new("meadow.scene");
    fs::write(
        dir.join(source),
        "name meadow\nkind terrain\nterrain flat.terrain\ncheckpoint hill 32 2 32 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n",
    )?;
    fs::write(dir.join("paint.json"), r#"{"strokes":[]}"#)?;
    let open = || LiveScene::open_game(&dir, source, &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    let pic = Picture::looking(
        Vec3::new(32., 40., 32.),
        Vec3::new(0., -1., -0.01),
        1280.,
        720.,
        0.6,
        0.,
    );
    let mut input = |brush: &mut Brush, x, y, left, right| {
        let mut p = EditorInput {
            x,
            y,
            buttons: [left, right, false],
            ..Default::default()
        };
        brush.update(&mut live, &mut p, pic, true);
        brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
    };
    macro_rules! click {
        ($x:expr,$y:expr) => {{
            input(&mut brush, $x, $y, true, false);
            input(&mut brush, $x, $y, false, false);
        }};
    }
    click!(455., 32.);
    click!(100., 128.);
    for (x, y) in [(500., 250.), (800., 250.), (800., 480.), (500., 480.)] {
        click!(x, y);
    }
    let original = brush.draft.polygon.clone();
    assert_eq!(original.len(), 4, "{}", brush.note);
    input(&mut brush, 650., 250., true, false);
    input(&mut brush, 650., 215., true, false);
    input(&mut brush, 650., 215., false, false);
    let moved = brush.draft.polygon.clone();
    assert_ne!(moved[0], original[0]);
    assert_ne!(moved[1], original[1]);
    assert_eq!(&moved[2..], &original[2..]);
    for (offset, n) in [(20., 5), (58., 4)] {
        input(&mut brush, 650., 215., false, true);
        input(&mut brush, 650., 215., false, false);
        assert!(brush.boundary.popup.is_some());
        click!(700., 215. + offset);
        assert_eq!(brush.draft.polygon.len(), n);
    }
    assert_eq!(brush.draft.polygon, moved);
    click!(185., 397.);
    click!(345., 469.);
    click!(300., 596.);
    assert_eq!(brush.note, "Saved to scene");
    let reopened = open()?;
    let g = reopened.terrain_grass().unwrap();
    assert_eq!(g.polygon(0).unwrap(), moved.as_slice());
    assert_eq!(g.scales(0)[1], [1., 1.1]);
    assert_eq!(g.mix(0)[0], g.mix(0)[1]);

    // Start another polygon from the selected zone's mix.
    click!(110., 532.);
    for (x, y) in [(860., 210.), (980., 210.), (960., 330.)] {
        click!(x, y);
    }
    click!(170., 596.);
    click!(300., 532.); // Delete zone
    click!(300., 532.); // Same position cancels an accidental double-click.
    click!(300., 596.);
    let both = open()?;
    let pair = both.terrain_grass().unwrap();
    assert_eq!(pair.strokes().len(), 2);
    assert_eq!(pair.mix(0), pair.mix(1));
    assert_eq!(pair.scales(0), pair.scales(1));
    assert_eq!(pair.polygon(1).unwrap().len(), 3);

    click!(300., 532.);
    click!(105., 532.); // Yes, delete zone
    click!(300., 590.);
    assert_eq!(open()?.terrain_grass().unwrap().to_json(), g.to_json());
    click!(65., 590.); // Undo and save the restored paint.
    click!(300., 590.);
    assert_eq!(open()?.terrain_grass().unwrap().to_json(), pair.to_json());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn browse_overlapping_zones_from_altitude_and_save_an_underlying_zone(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-flora-list-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    let packed = dir.join("flat.terrain");
    fs::write(&raw, vec![0; 257 * 257 * 2])?;
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 24.])?;
    fs::write(dir.join("list.scene"), "name list\nkind terrain\nterrain flat.terrain\nterrain-spacing 10\ncheckpoint hill 512 500 512 yaw 0\ncheck hill mean 1\nterrain-grass paint.json\n")?;
    let strokes = (1..=10)
        .map(|i| {
            Stroke {
                center: [512., 512.],
                radius: 20.,
                density: i,
                seed: i,
                width: 0.01,
                length: [0.2, 0.3],
            }
            .to_json()
        })
        .collect();
    fs::write(
        dir.join("paint.json"),
        genos_json::encode(&object([("strokes", array(strokes))])),
    )?;
    let open = || LiveScene::open_game(&dir, Path::new("list.scene"), &dir);
    let mut live = open()?;
    let mut brush = Brush::new(false, &dir, &live)?;
    let pic = Picture::looking(
        Vec3::new(512., 500., 512.),
        Vec3::new(0., -1., -0.01),
        1280.,
        720.,
        0.6,
        0.,
    );
    let mut click = |brush: &mut Brush, x, y, shift| {
        for down in [true, false] {
            let mut p = EditorInput {
                x,
                y,
                shift,
                buttons: [down, false, false],
                ..Default::default()
            };
            brush.update(&mut live, &mut p, pic, true);
            brush.overlay(&mut vec![], &mut vec![], [1280., 720.]);
        }
        brush.take_frame(&live, pic)
    };
    click(&mut brush, 460., 32., false);
    click(&mut brush, 640., 360., true);
    assert!(brush.panel.point.is_some());
    click(&mut brush, 320., 480., false);
    let eye = click(&mut brush, 330., 202., false).ok_or("missing frame")?;
    assert!(eye.y > 20. && eye.y < 100.);
    click(&mut brush, 180., 124., false);
    click(&mut brush, 640., 360., true);
    click(&mut brush, 300., 596., false);
    let reopened = open()?;
    let paint = reopened.terrain_grass().unwrap().strokes();
    assert_eq!(
        paint.iter().map(|s| s.density).collect::<Vec<_>>(),
        [1, 3, 3, 4, 5, 6, 7, 8, 9, 10]
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}
