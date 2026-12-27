use super::{
    blotch, count, error, excess, fs, grid, linear, r, score, Frame, Map, Result, Sequence, Value,
};
fn pictures() -> Result {
    let root = std::env::temp_dir().join(format!(
        "genos-oracle-{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    for (name, code) in [
        ("clip196", 196),
        ("clip197", 197),
        ("clip199", 199),
        ("clip-both", 199),
        ("clip-big", 199),
        ("slant-clip", 199),
        ("gloss-clip", 199),
    ] {
        let dir = root.join("oracle").join(name);
        fs::create_dir_all(&dir)?;
        let width = if name == "clip-big" { 16 } else { 8 };
        let mut pixels = vec![if name == "clip-both" { 199 } else { 40 }; width * width * 3];
        let i = if name == "slant-clip" { 36 } else { 0 };
        pixels[3 * i..3 * i + 3].fill(code);
        let size = u32::try_from(width)?;
        fs::write(
            dir.join("f0001-live.png"),
            genos_load::encode_rgb(size, size, &pixels),
        )?;
        let reference =
            genos_load::encode_rgb(8, 8, &[if name == "clip-both" { 199 } else { 40 }; 192]);
        fs::write(dir.join("f0001-reference.png"), &reference)?;
        if name == "gloss-clip" {
            fs::write(dir.join("f0001-reference-spec.png"), reference)?;
        }
    }
    let result = score(&root);
    fs::remove_dir_all(root)?;
    let results = result?;
    let read = |name: &str, key: &str| {
        results
            .get(name)
            .and_then(|v| v.get(key))
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    for name in ["clip196", "clip197"] {
        assert!(read(name, "over_ceiling_px") == 0. && read(name, "ref_err_mean") > 0.5);
    }
    assert!(
        (1.0..20.).contains(&read("clip199", "ref_err_mean"))
            && read("clip199", "blotch_worst") < 10.
            && read("clip199", "energy_mean") < 20.
    );
    assert!((read("clip199", "over_ceiling_frac") - 1. / 64.).abs() < 0.001);
    assert!((1.0..40.).contains(&read("slant-clip", "slant_mid_err_mean")));
    assert!((1.0..30.).contains(&read("gloss-clip", "spec_err_near_mean")));
    assert!((0.1..10.).contains(&read("clip-big", "ref_err_mean")));
    assert!(
        read("clip-both", "ref_err_mean") < 1e-6
            && (read("clip-both", "over_ceiling_px") - 64.).abs() < 1e-9
            && read("clip-both", "energy_mean") < 2.
    );
    Ok(())
}
pub fn run() -> Result {
    let x = 180. / 255. - 0.64;
    assert!(
        (linear(&[128; 3]) - 128. / 255.).abs() < 1e-3
            && (linear(&[180; 3]) - (0.64 + 1.1 * x / (0.14 - x))).abs() < 1e-2
    );
    let flat = Frame::make(160, 90, |_, _| 0.3);
    let blob = |n| {
        Frame::make(160, 90, |x, y| {
            if (72..88).contains(&x) && (37..53).contains(&y) {
                0.3 + n
            } else {
                0.3
            }
        })
    };
    let bias = blotch(&Frame::make(160, 90, |_, _| 0.36), &flat);
    let b = blotch(&blob(0.06), &flat);
    assert!(bias < 1e-9 && b > 1e-3 && (blotch(&blob(0.12), &flat) / b - 2.).abs() < 0.05);
    let mask = Frame::make(160, 90, |_, _| 0.);
    assert!(
        error(&blob(0.06).mid(), &flat.mid(), None, &mask.mid(), false).1
            > 3. * error(&blob(0.06), &flat, None, &mask, false).1
    );
    let edge: Sequence = (0..3)
        .map(|i| {
            (
                i,
                Frame::make(48, 48, |x, _| if x < 12 + 8 * i { 0.5 } else { 0. }).tiles(8),
            )
        })
        .collect();
    let mut board = edge.clone();
    board.insert(
        2,
        Frame::make(6, 6, |x, y| {
            edge[&2].at(x, y) + if (x + y) % 2 == 1 { 0.2 } else { 0. }
        }),
    );
    let mut s = Map::new();
    excess(&mut s, &edge, &edge);
    assert_eq!(s["grid_excess_worst"], r(0.));
    excess(&mut s, &board, &edge);
    assert!(s["grid_excess_worst"].as_f64() > Some(0.15));
    assert_eq!(s["grid_excess_steps"], count(2));
    pictures()?;
    grid::self_test();
    println!("oracle_metrics self-test ok");
    Ok(())
}
