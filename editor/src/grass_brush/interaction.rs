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
    fs::remove_dir_all(dir)?;
    Ok(())
}
