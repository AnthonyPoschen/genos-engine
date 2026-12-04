//! Reading a reference drawing: the front profile of a side view, with the
//! guide lines, dimension marks and lettering of a proportion sheet left
//! out, and the landmarks along it as a reference record.
//!
//! Concept sheets (a Fairbanks head, a car's side elevation) carry long
//! straight guide lines, dimension lines with arrowheads and ticks, and
//! measurements in text. None of it is the subject. The drawing is cleaned
//! in three passes: ink on long straight horizontal or vertical runs goes
//! (guide and dimension lines); then each remaining connected stroke goes
//! if it is small (letters, arrowheads, dashes), dead straight (a broken
//! dimension line), or mostly made of short straight runs (a dimension
//! mark with its ticks). The front profile is then traced row by row from
//! its most forward point, each row taking the ink nearest the row before,
//! so a stray mark beside the face can't pull it off course. The landmarks
//! on it are found exactly as on a mesh ([`super::profile::extrema`]).

use std::collections::{BTreeMap, VecDeque};

use super::profile::{extrema, Extremum};
use crate::reference::count;

/// A greyscale drawing, row-major, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub width: usize,
    pub height: usize,
    pub luma: Vec<u8>,
}

impl Drawing {
    /// Decode PNG or JPEG bytes, cut to `crop` (`[x, y, w, h]` pixels).
    ///
    /// # Errors
    /// The image doesn't decode or the crop is outside it.
    pub fn decode(bytes: &[u8], crop: Option<[usize; 4]>) -> Result<Self, String> {
        let image = genos_load::decode_image(bytes).map_err(|e| format!("image: {e:?}"))?;
        let iw = usize::try_from(image.width).unwrap_or(0);
        let ih = usize::try_from(image.height).unwrap_or(0);
        let [cx, cy, cw, ch] = crop.unwrap_or([0, 0, iw, ih]);
        if cw == 0 || ch == 0 || cx + cw > iw || cy + ch > ih {
            return Err(format!(
                "crop {cx},{cy} {cw}x{ch} is outside the {iw}x{ih} image"
            ));
        }
        let mut luma = Vec::with_capacity(cw * ch);
        for row in cy..cy + ch {
            for col in cx..cx + cw {
                let at = (row * iw + col) * 4;
                let px = |k: usize| u32::from(image.pixels.get(at + k).copied().unwrap_or(255));
                let sum = px(0) * 3 + px(1) * 6 + px(2);
                luma.push(u8::try_from(sum / 10).unwrap_or(u8::MAX));
            }
        }
        Ok(Self {
            width: cw,
            height: ch,
            luma,
        })
    }
}

/// How a drawing is cleaned and read. Shares are of the drawing's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Read {
    /// Darker than this is ink.
    pub ink_below: u8,
    /// A straight run this long is a guide or dimension line.
    pub line_share: f64,
    /// Straight runs this long count toward a stroke being a mark.
    pub short_share: f64,
    /// A stroke smaller than this across is lettering or an arrowhead.
    pub min_share: f64,
    /// A stroke with more than this share of its ink on short straight
    /// runs is a dimension mark.
    pub straight_share: f64,
    /// The subject faces right (its front is the right edge).
    pub facing_right: bool,
    /// How far, as a share of the width, the profile may jump per row.
    pub jump_share: f64,
    /// Landmark smoothing, reach and prominence, shares of the height.
    pub smooth: f64,
    pub reach: f64,
    pub min_prominence: f64,
}

impl Default for Read {
    fn default() -> Self {
        Self {
            ink_below: 120,
            line_share: 0.15,
            short_share: 0.03,
            min_share: 0.06,
            straight_share: 0.5,
            facing_right: true,
            jump_share: 0.03,
            smooth: 0.015,
            reach: 0.12,
            min_prominence: 0.006,
        }
    }
}

/// Pixels on straight runs at least `len` long, across rows and columns.
fn straight_runs(ink: &[bool], wide: usize, tall: usize, len: usize) -> Vec<bool> {
    let mut out = vec![false; ink.len()];
    let mut mark = |cells: &mut dyn Iterator<Item = usize>| {
        let mut run: Vec<usize> = Vec::new();
        for k in cells.chain(std::iter::once(usize::MAX)) {
            if k != usize::MAX && ink[k] {
                run.push(k);
                continue;
            }
            if run.len() >= len {
                for r in &run {
                    out[*r] = true;
                }
            }
            run.clear();
        }
    };
    for row in 0..tall {
        mark(&mut (0..wide).map(|col| row * wide + col));
    }
    for col in 0..wide {
        mark(&mut (0..tall).map(|row| row * wide + col));
    }
    out
}

/// Rows from a share of `tall`, at least one.
fn px(share: f64, tall: usize) -> usize {
    let want = share * count(tall);
    (1..tall.max(2)).find(|n| count(*n) >= want).unwrap_or(1)
}

/// The drawing's ink with guide lines, dimension marks and lettering gone.
#[must_use]
pub fn clean(drawing: &Drawing, read: &Read) -> Vec<bool> {
    let (wide, tall) = (drawing.width, drawing.height);
    let ink: Vec<bool> = drawing.luma.iter().map(|l| *l < read.ink_below).collect();
    let lines = straight_runs(&ink, wide, tall, px(read.line_share, tall));
    let rest: Vec<bool> = ink.iter().zip(&lines).map(|(i, l)| *i && !l).collect();
    let short = straight_runs(&rest, wide, tall, px(read.short_share, tall));
    let min_across = read.min_share * count(tall);
    let mut seen = vec![false; rest.len()];
    let mut kept = vec![false; rest.len()];
    for start in 0..rest.len() {
        if !rest[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        let mut stroke = Vec::new();
        while let Some(k) = queue.pop_front() {
            stroke.push(k);
            let (row, col) = (k / wide, k % wide);
            for dr in 0..3usize {
                for dc in 0..3usize {
                    let (Some(nr), Some(nc)) =
                        ((row + dr).checked_sub(1), (col + dc).checked_sub(1))
                    else {
                        continue;
                    };
                    if nr >= tall || nc >= wide {
                        continue;
                    }
                    let n = nr * wide + nc;
                    if rest[n] && !seen[n] {
                        seen[n] = true;
                        queue.push_back(n);
                    }
                }
            }
        }
        let rows = stroke.iter().map(|k| k / wide);
        let cols = stroke.iter().map(|k| k % wide);
        let tall_span = rows.clone().max().unwrap_or(0) - rows.min().unwrap_or(0);
        let wide_span = cols.clone().max().unwrap_or(0) - cols.min().unwrap_or(0);
        let across = count(tall_span).hypot(count(wide_span));
        let on_short = stroke.iter().filter(|k| short[**k]).count();
        let marky = count(on_short) > read.straight_share * count(stroke.len());
        if across >= min_across && tall_span.min(wide_span) > 3 && !marky {
            for k in stroke {
                kept[k] = true;
            }
        }
    }
    kept
}

/// The front profile of cleaned ink: per row, how far forward the outline
/// is, in pixels, traced from the most forward row in the middle of the
/// drawing up and down, each row taking the ink nearest the row before and
/// stopping where nothing is near for a fiftieth of the height.
#[must_use]
pub fn front_profile(kept: &[bool], wide: usize, tall: usize, read: &Read) -> Vec<Option<f64>> {
    let forward = |col: usize| {
        if read.facing_right {
            count(col)
        } else {
            count(wide - 1 - col)
        }
    };
    let rows: Vec<Vec<f64>> = (0..tall)
        .map(|row| {
            (0..wide)
                .filter(|col| kept[row * wide + col])
                .map(forward)
                .collect()
        })
        .collect();
    let best = |r: &Vec<f64>| r.iter().copied().fold(f64::NAN, f64::max);
    let (lo, hi) = (tall / 5, tall * 4 / 5);
    let Some(start) = (lo..hi)
        .filter(|r| !rows[*r].is_empty())
        .max_by(|a, b| best(&rows[*a]).total_cmp(&best(&rows[*b])))
    else {
        return vec![None; tall];
    };
    let jump = read.jump_share * count(wide);
    // A gap where a removed guide line crossed the outline is a few rows;
    // past the crown or the end of the outline there is nothing near.
    let give_up = 0.02 * count(tall);
    let mut out = vec![None; tall];
    out[start] = Some(best(&rows[start]));
    for down in [true, false] {
        let mut prev = best(&rows[start]);
        let mut miss = 0usize;
        let mut row = start;
        loop {
            row = if down {
                row + 1
            } else if let Some(r) = row.checked_sub(1) {
                r
            } else {
                break;
            };
            if row >= tall {
                break;
            }
            let near = rows[row]
                .iter()
                .copied()
                .filter(|f| (f - prev).abs() <= jump * count(miss + 1))
                .min_by(|a, b| (a - prev).abs().total_cmp(&(b - prev).abs()));
            if let Some(f) = near {
                out[row] = Some(f);
                prev = f;
                miss = 0;
            } else {
                miss += 1;
                if count(miss) > give_up {
                    break;
                }
            }
        }
    }
    // Over the top of the head the outline runs across the rows, so the
    // trace stops short of the crown: the crown is the highest ink within
    // half the drawing's width behind the most forward point (a dimension
    // tick far behind the subject is not its crown), and the trace is cut
    // there if it wandered higher.
    let front = best(&rows[start]);
    let behind = 0.5 * count(wide);
    let crown = (0..tall).find(|r| rows[*r].iter().any(|f| front - f <= behind));
    if let Some(crown) = crown {
        for row in out.iter_mut().take(crown) {
            *row = None;
        }
    }
    let traced_top = out.iter().position(Option::is_some);
    if let (Some(crown), Some(top)) = (crown, traced_top) {
        if crown < top {
            let highest = rows[crown]
                .iter()
                .copied()
                .filter(|f| front - f <= behind)
                .fold(f64::NAN, f64::max);
            out[crown] = Some(highest);
        }
    }
    out
}

/// The landmarks along a drawing's front profile.
#[must_use]
pub fn landmarks(drawing: &Drawing, read: &Read) -> Vec<Extremum> {
    let kept = clean(drawing, read);
    let profile = front_profile(&kept, drawing.width, drawing.height, read);
    let tall = drawing.height;
    extrema(
        &profile,
        px(read.smooth, tall),
        px(read.reach, tall),
        read.min_prominence * count(tall),
    )
}

/// The landmarks as a reference record, keyed by kind and place relative
/// to the main peak: `profile.peak.0` is the main peak, `profile.peak.-1`
/// the next peak above it, `profile.valley.1` the first valley below it,
/// and so on. Values are shares of the crown-to-main-peak span. A check's
/// `reference_key` names one of these.
#[must_use]
pub fn record(found: &[Extremum]) -> BTreeMap<String, f64> {
    let main = found
        .iter()
        .find(|e| e.peak && (e.at - 1.0).abs() < 1e-9)
        .map_or(f64::NAN, |e| e.row);
    let mut out = BTreeMap::new();
    for peak in [true, false] {
        let word = if peak { "peak" } else { "valley" };
        let of_kind: Vec<&Extremum> = found.iter().filter(|e| e.peak == peak).collect();
        let above: Vec<&&Extremum> = of_kind.iter().filter(|e| e.row < main).collect();
        let below: Vec<&&Extremum> = of_kind.iter().filter(|e| e.row > main).collect();
        for (k, e) in above.iter().rev().enumerate() {
            out.insert(format!("profile.{word}.-{}", k + 1), e.at);
        }
        for (k, e) in below.iter().enumerate() {
            out.insert(format!("profile.{word}.{}", k + 1), e.at);
        }
        if peak {
            out.insert("profile.peak.0".to_owned(), 1.0);
        }
    }
    out
}
