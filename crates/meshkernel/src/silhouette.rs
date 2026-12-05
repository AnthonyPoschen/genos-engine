//! A reference's silhouette as an outline: the polygon round the subject in
//! a photo or drawing, in the image's own pixels, ready for `outline_fit`,
//! `outline_deviation` and `select` by outline. The background is taken from
//! the image border, so a dark subject on a light ground and a light subject
//! on a dark one both work; specks are opened away, one connected piece is
//! kept (the largest, or the one under a seed), and the boundary is traced
//! and simplified. Anything left out of the mask on purpose (a crop, erased
//! boxes) is passed in and reported back, never applied silently.

/// What to extract.
#[derive(Clone, Debug)]
pub struct Params {
    /// How far a pixel's brightness must be from the background's to count.
    pub threshold: f64,
    /// Blur radius in pixels applied first.
    pub blur: usize,
    /// Radius in pixels of the opening that removes specks and hairs.
    pub open: usize,
    /// Boundary simplification tolerance in pixels.
    pub simplify: f64,
    /// A pixel inside the piece to keep, instead of the largest piece.
    pub seed: Option<[usize; 2]>,
    /// `[x0, y0, x1, y1]` pixels outside which nothing counts.
    pub crop: Option<[usize; 4]>,
    /// Boxes forced to background and boxes forced to foreground.
    pub erase: Vec<[usize; 4]>,
    pub add: Vec<[usize; 4]>,
}

/// The traced silhouette.
#[derive(Clone, Debug)]
pub struct Silhouette {
    pub points: Vec<[f64; 2]>,
    pub background: f64,
    pub area: usize,
    pub bbox: [usize; 4],
}

fn box_filter(src: &[f64], w: usize, h: usize, r: usize) -> Vec<f64> {
    if r == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0; w * h];
    let n_f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    for y in 0..h {
        let mut sum = 0.0;
        let mut count = 0_usize;
        for x in 0..r.min(w) {
            sum += src[y * w + x];
            count += 1;
        }
        for x in 0..w {
            if x + r < w {
                sum += src[y * w + x + r];
                count += 1;
            }
            if x > r {
                sum -= src[y * w + x - r - 1];
                count -= 1;
            }
            tmp[y * w + x] = sum / n_f(count.max(1));
        }
    }
    let mut out = vec![0.0; w * h];
    for x in 0..w {
        let mut sum = 0.0;
        let mut count = 0_usize;
        for y in 0..r.min(h) {
            sum += tmp[y * w + x];
            count += 1;
        }
        for y in 0..h {
            if y + r < h {
                sum += tmp[(y + r) * w + x];
                count += 1;
            }
            if y > r {
                sum -= tmp[(y - r - 1) * w + x];
                count -= 1;
            }
            out[y * w + x] = sum / n_f(count.max(1));
        }
    }
    out
}

/// Erode (`keep_all`: every pixel in the window set) or dilate (any set).
fn morph(mask: &[bool], w: usize, h: usize, r: usize, erode: bool) -> Vec<bool> {
    let pass = |src: &[bool], horizontal: bool| {
        let mut out = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let (lo, hi) = if horizontal {
                    (x.saturating_sub(r), (x + r).min(w - 1))
                } else {
                    (y.saturating_sub(r), (y + r).min(h - 1))
                };
                let at = |k: usize| {
                    if horizontal {
                        src[y * w + k]
                    } else {
                        src[k * w + x]
                    }
                };
                out[y * w + x] = if erode {
                    (lo..=hi).all(at)
                } else {
                    (lo..=hi).any(at)
                };
            }
        }
        out
    };
    let a = pass(mask, true);
    pass(&a, false)
}

/// The connected piece (4-connected) to keep: under `seed`, else the largest.
fn piece(mask: &[bool], w: usize, h: usize, seed: Option<[usize; 2]>) -> Result<Vec<bool>, String> {
    let mut label = vec![0_u32; w * h];
    let (mut best, mut best_size, mut next) = (0_u32, 0_usize, 0_u32);
    let mut chosen = None;
    if let Some([sx, sy]) = seed {
        if sx >= w || sy >= h || !mask[sy * w + sx] {
            return Err(format!(
                "the seed pixel ({sx}, {sy}) is not inside the subject: pick a pixel on it"
            ));
        }
    }
    for start in 0..w * h {
        if !mask[start] || label[start] != 0 {
            continue;
        }
        next += 1;
        let mut stack = vec![start];
        label[start] = next;
        let mut size = 0;
        while let Some(p) = stack.pop() {
            size += 1;
            let (x, y) = (p % w, p / w);
            let mut push = |q: usize| {
                if mask[q] && label[q] == 0 {
                    label[q] = next;
                    stack.push(q);
                }
            };
            if x > 0 {
                push(p - 1);
            }
            if x + 1 < w {
                push(p + 1);
            }
            if y > 0 {
                push(p - w);
            }
            if y + 1 < h {
                push(p + w);
            }
        }
        if size > best_size {
            (best, best_size) = (next, size);
        }
        if let Some([sx, sy]) = seed {
            if label[sy * w + sx] == next {
                chosen = Some(next);
            }
        }
    }
    let keep = chosen.unwrap_or(best);
    if keep == 0 {
        return Err("nothing differs from the background by the threshold: lower threshold".into());
    }
    Ok(label.iter().map(|l| *l == keep).collect())
}

/// Moore-neighbour trace of the outer boundary, as pixel centres.
fn trace(mask: &[bool], w: usize, h: usize) -> Vec<[usize; 2]> {
    const DIRS: [(isize, isize); 8] = [
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
    ];
    let Some(start) = mask.iter().position(|m| *m) else {
        return Vec::new();
    };
    let at = |x: isize, y: isize| {
        usize::try_from(x)
            .ok()
            .zip(usize::try_from(y).ok())
            .is_some_and(|(x, y)| x < w && y < h && mask[y * w + x])
    };
    let (sx, sy) = (
        isize::try_from(start % w).unwrap_or(0),
        isize::try_from(start / w).unwrap_or(0),
    );
    let mut out = vec![[start % w, start / w]];
    let (mut cx, mut cy, mut back) = (sx, sy, 0_usize);
    let limit = 4 * (w + h) * 8 + mask.len();
    for _ in 0..limit {
        let mut found = None;
        for k in 1..=8 {
            let d = (back + k) % 8;
            let (nx, ny) = (cx + DIRS[d].0, cy + DIRS[d].1);
            if at(nx, ny) {
                found = Some((nx, ny, d));
                break;
            }
        }
        let Some((nx, ny, d)) = found else { break };
        // The new backtrack is the neighbour examined just before this one.
        back = (d + 5) % 8;
        (cx, cy) = (nx, ny);
        if cx == sx && cy == sy {
            break;
        }
        out.push([
            usize::try_from(cx).unwrap_or(0),
            usize::try_from(cy).unwrap_or(0),
        ]);
    }
    out
}

fn simplify(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if points.len() < 4 || tolerance <= 0.0 {
        return points.to_vec();
    }
    // Close the loop: split at the two points farthest apart, simplify each half.
    let far = (0..points.len())
        .max_by(|a, b| dist(points[0], points[*a]).total_cmp(&dist(points[0], points[*b])))
        .unwrap_or(1);
    let mut first = rdp(&points[..=far], tolerance);
    let mut second_in: Vec<[f64; 2]> = points[far..].to_vec();
    second_in.push(points[0]);
    let second = rdp(&second_in, tolerance);
    first.pop();
    first.extend(second);
    first.pop();
    first
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rdp(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    let (a, b) = (points[0], points[points.len() - 1]);
    let gap = |p: [f64; 2]| {
        let len = dist(a, b);
        if len < 1e-12 {
            dist(a, p)
        } else {
            ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs() / len
        }
    };
    let worst = (1..points.len().saturating_sub(1))
        .max_by(|i, j| gap(points[*i]).total_cmp(&gap(points[*j])));
    match worst {
        Some(i) if gap(points[i]) > tolerance => {
            let mut left = rdp(&points[..=i], tolerance);
            left.pop();
            left.extend(rdp(&points[i..], tolerance));
            left
        }
        _ => vec![a, b],
    }
}

/// The silhouette of a `w` by `h` brightness image.
///
/// # Errors
/// Nothing differs from the background, or the seed is not on the subject.
pub fn extract(lum: &[f64], w: usize, h: usize, params: &Params) -> Result<Silhouette, String> {
    let blurred = box_filter(lum, w, h, params.blur);
    let mut border: Vec<f64> = (0..w)
        .flat_map(|x| [blurred[x], blurred[(h - 1) * w + x]])
        .chain((0..h).flat_map(|y| [blurred[y * w], blurred[y * w + w - 1]]))
        .collect();
    border.sort_by(f64::total_cmp);
    let background = border[border.len() / 2];
    let mut mask: Vec<bool> = blurred
        .iter()
        .map(|v| (v - background).abs() > params.threshold)
        .collect();
    let within =
        |x: usize, y: usize, b: &[usize; 4]| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
    for y in 0..h {
        for x in 0..w {
            if params.add.iter().any(|b| within(x, y, b)) {
                mask[y * w + x] = true;
            }
            if params.erase.iter().any(|b| within(x, y, b))
                || params.crop.is_some_and(|c| !within(x, y, &c))
            {
                mask[y * w + x] = false;
            }
        }
    }
    if params.open > 0 {
        mask = morph(&mask, w, h, params.open, true);
        mask = morph(&mask, w, h, params.open, false);
    }
    let kept = piece(&mask, w, h, params.seed)?;
    let boundary = trace(&kept, w, h);
    let f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let points = simplify(
        &boundary
            .iter()
            .map(|p| [f(p[0]), f(p[1])])
            .collect::<Vec<_>>(),
        params.simplify,
    );
    let area = kept.iter().filter(|k| **k).count();
    let bbox = boundary
        .iter()
        .fold([usize::MAX, usize::MAX, 0, 0], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        });
    Ok(Silhouette {
        points,
        background,
        area,
        bbox,
    })
}
