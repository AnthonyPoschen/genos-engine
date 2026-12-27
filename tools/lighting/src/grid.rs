use crate::{count, frame::Frame, mean, median, number, rounded};
use genos_json::{float, object, Value};
#[must_use]
pub fn score(a: &Frame, b: &Frame) -> (f64, f64) {
    if a.w < 3 || a.h < 3 {
        return (0., 0.);
    }
    let d = b.diff(a, false);
    let step = mean(&d.v.iter().map(|v| v.abs()).collect::<Vec<_>>());
    let mut sum = 0.;
    for y in 0..a.h {
        for x in 0..a.w {
            let mut nb = [0.; 8];
            let mut n = 0;
            for j in -1isize..=1 {
                for i in -1isize..=1 {
                    if i != 0 || j != 0 {
                        nb[n] = d.at(
                            x.saturating_add_signed(i).min(d.w - 1),
                            y.saturating_add_signed(j).min(d.h - 1),
                        );
                        n += 1;
                    }
                }
            }
            sum += (d.at(x, y) - median(&mut nb)).abs();
        }
    }
    (sum / number(d.v.len()) / (step + 0.001), step)
}
#[must_use]
pub fn analyse(tiles: &[Frame], tol: f64, stride: usize) -> Value {
    let (mut worst, mut at, mut worst_step, mut longest, mut run, mut convergence) =
        (0., 0, 0., 0, 0, 0);
    for i in (stride..tiles.len()).step_by(stride) {
        let (g, step) = score(&tiles[i - stride], &tiles[i]);
        if step < 0.002 {
            run = 0;
            continue;
        }
        run = if g > 0.15 { run + stride } else { 0 };
        longest = longest.max(run);
        if g > worst {
            worst = g;
            at = i;
            worst_step = step;
        }
    }
    for (i, t) in tiles.iter().enumerate() {
        if t.diff(&tiles[tiles.len() - 1], true)
            .v
            .iter()
            .any(|&v| v > tol)
        {
            convergence = i + 1;
        }
    }
    object([
        ("frames", count(tiles.len())),
        ("grid_worst", float(rounded(worst, 4))),
        ("grid_worst_frame", count(at)),
        ("grid_worst_step", float(rounded(worst_step, 5))),
        ("grid_longest_run", count(longest)),
        ("converge_frames", count(convergence)),
    ])
}
/// # Panics
/// The detector misses a checkerboard or flags a smooth ramp.
pub fn self_test() {
    let synth = |smooth| {
        let frames: Vec<_> = (0..40)
            .map(|i| {
                Frame::make(128, 128, |x, y| {
                    let base = 0.3 + 0.4 * number(x) / 128.;
                    if smooth {
                        base * (0.5 + number(i) / 80.)
                    } else if ((y / 16 * 8 + x / 16) * 37) % 64 < i * 64 / 24 {
                        base
                    } else {
                        base * 0.5
                    }
                })
                .tiles(8)
            })
            .collect();
        analyse(&frames, 0.02, 1)
    };
    let s = synth(true);
    let c = synth(false);
    assert!(s
        .get("grid_worst")
        .and_then(Value::as_f64)
        .is_some_and(|v| v < 0.15));
    assert!(c
        .get("grid_worst")
        .and_then(Value::as_f64)
        .is_some_and(|v| v > 0.5));
    assert!(c
        .get("converge_frames")
        .and_then(Value::as_u64)
        .is_some_and(|v| v > 20));
    println!(
        "{}\nself-test ok",
        genos_json::encode(&object([("smooth", s), ("checker", c)]))
    );
}
