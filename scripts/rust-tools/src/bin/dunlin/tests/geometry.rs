use super::super::{
    finishes::Finish,
    forms::{make, surface},
    math::{average, cross, dot, number, sub, unit, Point},
    Result,
};

fn bounds(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    })
}
#[test]
fn tread_inside_both_rims() -> Result<()> {
    let solids = make()?;
    for name in ["boot_l", "boot_r"] {
        let mut tread: Vec<_> = solids
            .iter()
            .filter(|s| s.finish == "tread" && s.part == name)
            .map(|s| &s.points)
            .collect();
        tread.sort_by(|a, b| {
            bounds(a.iter().map(|p| p[1]))
                .1
                .total_cmp(&bounds(b.iter().map(|p| p[1])).1)
        });
        let sole = tread.pop().ok_or("missing sole")?;
        let floor = bounds(sole.iter().map(|p| p[1])).0;
        let rim: Vec<_> = sole
            .iter()
            .copied()
            .filter(|p| (p[1] - floor).abs() < 1e-6)
            .collect();
        let blocks: Vec<_> = tread.iter().flat_map(|points| points.iter()).collect();
        assert!(!blocks.is_empty() && rim.len() > 3);
        for block in tread {
            let (low, high) = bounds(block.iter().map(|p| p[1]));
            assert!(low.abs() < 1e-6 && high > floor);
        }
        for &start in &rim {
            for &end in &rim {
                if sub(start, end).iter().all(|x| x.abs() < 1e-9) {
                    continue;
                }
                let normal = unit(cross(sub(end, start), [0., 1., 0.]));
                let depth = |p| dot(normal, sub(p, start));
                if rim.iter().all(|&p| depth(p) >= -1e-7) {
                    assert!(blocks.iter().all(|&&p| depth(p) >= 2.));
                }
            }
        }
        let (heel, toe) = bounds(rim.iter().map(|p| p[2]));
        let (first, last) = bounds(blocks.iter().filter(|p| p[1].abs() < 1e-6).map(|p| p[2]));
        assert!(first - heel < 20. && toe - last < 20.);
    }
    Ok(())
}

#[test]
fn portrait_profile() -> Result<()> {
    let solids = make()?;
    let face = &solids
        .iter()
        .find(|s| s.part == "face")
        .ok_or("missing face")?
        .points;
    let (low, high) = bounds(face.iter().map(|p| p[1]));
    assert!(low < 1490. && high > 1790.);
    for y in (1490..1670).step_by(5) {
        assert!(face
            .iter()
            .any(|p| p[2] < -42. && (p[1] - f64::from(y)).abs() < 2.));
    }
    let profile = |x, start, end, step, side| {
        (start..end)
            .step_by(step)
            .map(|y| surface(&solids, "face", [x, f64::from(y)], 2, side))
            .collect::<Result<Vec<_>>>()
    };
    let turn = |x| -> Result<usize> {
        let section = profile(x, 1520, 1610, 2, 1.)?;
        let rise = |w: &[f64]| w[1] - w[0];
        Ok(2 * section
            .windows(2)
            .enumerate()
            .max_by(|a, b| rise(a.1).total_cmp(&rise(b.1)))
            .ok_or("jaw")?
            .0)
    };
    for (side, limit, ear) in [(-1., 5., "ear_r"), (1., 24., "ear_l")] {
        assert!((10..26).contains(&(turn(side * 46.)? - turn(0.)?)));
        let width = |y| surface(&solids, "face", [50., y], 0, side).map(|x| side * x);
        assert!(width(1594.)? - width(1570.)? > 8. && width(1614.)? - width(1594.)? < 5.);
        let section = profile(0., 1530, 1610, 2, side)?;
        let angles: Vec<_> = section
            .windows(2)
            .map(|w| ((w[1] - w[0]) / 2.).atan().to_degrees())
            .collect();
        assert!(angles.windows(2).all(|w| (w[0] - w[1]).abs() < limit));
        assert_eq!(solids.iter().filter(|s| s.part == ear).count(), 1);
        let cheek = |z, y| {
            ["face", ear]
                .iter()
                .filter_map(|name| surface(&solids, name, [z, y], 0, side).ok())
                .map(|v| side * v)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        for y in (1646..1671).step_by(3) {
            let (min, max) = bounds((22..34).map(|z| cheek(f64::from(z), f64::from(y))));
            assert!(max - min < 0.65);
        }
        assert!(cheek(16., 1655.) - cheek(12., 1655.) > 3.);
    }
    for (x, start, end, step, limit) in [
        (0., 1625, 1666, 2, 5.),
        (-23., 1670, 1684, 1, 1.5),
        (23., 1670, 1684, 1, 1.5),
    ] {
        assert!(profile(x, start, end, step, 1.)?
            .windows(2)
            .all(|w| (w[0] - w[1]).abs() < limit));
    }
    Ok(())
}

fn contrast(colours: &[Point]) -> f64 {
    let brightness = |p: Point| p.iter().sum::<f64>() / 3.;
    let mean = brightness(average(colours));
    (colours
        .iter()
        .map(|&p| (brightness(p) - mean).powi(2))
        .sum::<f64>()
        / number(colours.len()))
    .sqrt()
}
#[test]
#[ignore = "requires LFS portrait"]
fn ear_colour_and_nape() -> Result<()> {
    let finish = Finish::load()?;
    let solids = make()?;
    for (side, ear) in [(-1., "ear_r"), (1., "ear_l")] {
        let patch = |part, material, low, high, back, front| -> Result<Vec<Point>> {
            let skin = solids
                .iter()
                .find(|s| s.part == part)
                .ok_or("missing skin")?;
            let mut colours = vec![];
            for face in &skin.triangles {
                let tri = face.map(|i| skin.points[i]);
                let [x, y, z] = average(&tri);
                if x * side > 59.
                    && low < y
                    && y < high
                    && back < z
                    && z < front
                    && cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))[0] * side > 0.
                {
                    colours.push(finish.complexion([x, y, z], material).0);
                }
            }
            assert!(colours.len() > 10);
            Ok(colours)
        };
        let skin = patch("face", "portrait", 1619., 1628., 6., 23.)?;
        let lobe = patch(ear, "ear", 1630., 1643., 6., 23.)?;
        let bowl = patch(ear, "ear", 1650., 1670., 2., 14.)?;
        assert!(sub(average(&skin), average(&lobe))
            .iter()
            .all(|v| v.abs() < 7.));
        assert!(contrast(&lobe) > 3.);
        assert!(sub(average(&lobe), average(&bowl)).iter().sum::<f64>() > 15.);
    }
    for (center, depth) in [(1540., -55.), (1660., -80.)] {
        let mut patch = vec![];
        for i in -28..28 {
            let x = f64::from(i) / 2.;
            for j in -16..16 {
                patch.push(
                    finish
                        .complexion(
                            [x, center + f64::from(j) / 2., depth + x * x / 135.],
                            "portrait",
                        )
                        .0,
                );
            }
        }
        assert!(contrast(&patch) > 5.);
    }
    Ok(())
}
