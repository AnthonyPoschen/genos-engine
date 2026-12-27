use genos_json::{array, encode, float, object, Value};
use genos_lighting_tools::{args, count, flag, frame::Frame, mean, option, rounded, Result};
use std::path::Path;
type Region = (usize, usize, usize, usize);
const RIGHT: Region = (1448, 520, 1478, 1048);
const LEFT: Region = (196, 520, 238, 1048);
const ARCH: (usize, usize) = (2526, 1376);
const SIZE: (usize, usize) = (1920, 1080);

fn load(path: &Path, size: (usize, usize)) -> Result<Frame> {
    let frame = Frame::load(path, |p| {
        if size == ARCH {
            f64::from(p[0])
        } else {
            (0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])).round()
        }
    })?;
    if frame.size() != size {
        return Err(format!(
            "{} is {:?}, expected {size:?}",
            path.display(),
            frame.size()
        )
        .into());
    }
    Ok(frame)
}
fn crop(frame: &Frame, (a, b, c, d): Region) -> Frame {
    Frame::make(c - a, d - b, |x, y| frame.at(x + a, y + b))
}
fn reversals(samples: &[Vec<f64>]) -> Value {
    let (mut low, mut high, mut peak) = (0, 0, 0f64);
    for triple in samples.windows(3) {
        for i in 0..triple[0].len() {
            let a = triple[1][i] - triple[0][i];
            let b = triple[2][i] - triple[1][i];
            if a * b < 0. {
                let turn = a.abs().min(b.abs());
                low += usize::from(turn >= 8.);
                high += usize::from(turn >= 24.);
                peak = peak.max(turn);
            }
        }
    }
    object([
        ("at_least_8", count(low)),
        ("at_least_24", count(high)),
        ("peak", float(rounded(peak, 2))),
    ])
}
fn sponza(folder: &Path, first: i32) -> Result<Value> {
    let (mut right, mut left, mut ledge, mut stone) = (vec![], vec![], vec![], vec![]);
    for step in 12..=72 {
        let f = load(&folder.join(format!("frame-{:04}.png", step - first)), SIZE)?;
        right.push(crop(&f, RIGHT).tiles(6).v);
        left.push(crop(&f, LEFT).tiles(6).v);
        if (14..=18).contains(&step) {
            ledge.push(float(rounded(mean(&crop(&f, (1472, 520, 1478, 526)).v), 2)));
            stone.push(float(rounded(mean(&crop(&f, (1472, 565, 1478, 571)).v), 2)));
        }
    }
    Ok(object([
        ("ledge", array(ledge)),
        ("stone", array(stone)),
        ("right", reversals(&right)),
        ("left", reversals(&left)),
    ]))
}
fn compare(live: &Frame, reference: &Frame, near: bool, banner: bool) -> Value {
    let region = match (near, banner) {
        (false, false) => (724, 552, 1478, 728),
        (true, false) => (445, 489, 1400, 733),
        (false, true) => (1230, 592, 1435, 765),
        (true, true) => (1240, 491, 1510, 733),
    };
    let a = crop(live, region);
    let b = crop(reference, region);
    let (mut dark, mut bright) = (0, 0);
    for (&x, &y) in a.v.iter().zip(&b.v) {
        dark += usize::from(x < 50. && y > 150.);
        bright += usize::from(x >= 120. && y < 15.);
    }
    object([
        ("pixels", count(a.v.len())),
        ("dark", count(dark)),
        ("bright", count(bright)),
        ("total", count(dark + bright)),
    ])
}
fn arch(f: &Frame) -> Value {
    let dips = |a, b, c, d| {
        let mut n = 0;
        for y in b..d {
            for x in a..c {
                n +=
                    usize::from(f.at(x, y) < 40. && f.at(x, y - 1) > 155. && f.at(x, y + 1) > 155.);
            }
        }
        count(n)
    };
    object([
        ("trim", dips(820, 640, 1110, 689)),
        ("arch", dips(674, 541, 1510, 709)),
    ])
}
fn self_test() {
    let pair = [
        vec![101., 142.],
        vec![48., 141.],
        vec![94., 140.],
        vec![47., 137.],
        vec![96., 135.],
    ];
    assert_eq!(
        reversals(&pair),
        object([
            ("at_least_8", count(3)),
            ("at_least_24", count(3)),
            ("peak", float(47.))
        ])
    );
    assert_eq!(
        reversals(&[vec![49.], vec![48.], vec![48.]]).get("peak"),
        Some(&float(0.))
    );
    let mut image = Frame::make(SIZE.0, SIZE.1, |_, _| 0.);
    let off = crop(&image, RIGHT).tiles(6).v;
    let paint = |f: &mut Frame, (a, b, c, d): Region, v| {
        for y in b..d {
            f.v[y * f.w + a..y * f.w + c].fill(v);
        }
    };
    paint(&mut image, (1472, 520, 1478, 526), 24.);
    assert_eq!(
        reversals(&[off.clone(), crop(&image, RIGHT).tiles(6).v, off]).get("at_least_24"),
        Some(&count(1))
    );
    let mut stone = Frame::make(ARCH.0, ARCH.1, |_, _| 255.);
    for region in [
        (1002, 663, 1005, 664),
        (900, 670, 950, 672),
        (1200, 650, 1201, 651),
    ] {
        paint(&mut stone, region, 0.);
    }
    assert_eq!(
        arch(&stone),
        object([("trim", count(3)), ("arch", count(4))])
    );
    let mut reference = stone.clone();
    paint(&mut reference, (1002, 663, 1005, 664), 255.);
    paint(&mut reference, (500, 600, 502, 601), 0.);
    assert_eq!(
        compare(&stone, &reference, false, false).get("total"),
        Some(&count(3))
    );
    assert_eq!(
        compare(&stone, &reference, true, false),
        object([
            ("pixels", count(233_020)),
            ("dark", count(3)),
            ("bright", count(2)),
            ("total", count(5))
        ])
    );
    paint(&mut reference, (1418, 640, 1422, 644), 0.);
    paint(&mut stone, (1450, 680, 1452, 682), 0.);
    assert_eq!(
        compare(&stone, &reference, true, true),
        object([
            ("pixels", count(65340)),
            ("dark", count(4)),
            ("bright", count(16)),
            ("total", count(20))
        ])
    );
    println!("edge_metrics self-test passed");
}
fn main() -> Result {
    let help="edge_metrics --self-test | room IMAGE | arch IMAGE | arch-compare start|near IMAGE REFERENCE [--banner] | sponza FOLDER [--first-step 1]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    if a == ["--self-test"] {
        self_test();
        return Ok(());
    }
    let first = option(&mut a, "--first-step", "1")?.parse()?;
    let banner = flag(&mut a, "--banner");
    let r = match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["room", p] => {
            let v = crop(&load(Path::new(p), SIZE)?, (645, 145, 715, 225)).v;
            object([
                ("mean", float(rounded(mean(&v), 2))),
                ("peak", float(v.iter().copied().fold(0., f64::max))),
                ("above_200", count(v.iter().filter(|&&x| x > 200.).count())),
            ])
        }
        ["arch", p] => arch(&load(Path::new(p), ARCH)?),
        ["arch-compare", pose @ ("start" | "near"), p, r] => compare(
            &load(Path::new(p), ARCH)?,
            &load(Path::new(r), ARCH)?,
            *pose == "near",
            banner,
        ),
        ["sponza", p] => sponza(Path::new(p), first)?,
        _ => return Err(help.into()),
    };
    println!("{}", encode(&r));
    Ok(())
}
