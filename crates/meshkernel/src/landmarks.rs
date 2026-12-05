//! Face landmarks in a front view, found the same way in the reference's
//! brightness and the mesh's headlight render: the eyes are the row where the
//! sides of the face are darkest against a bright nose bridge; the nose base,
//! the mouth and the chin are the three deepest dark rows down the middle
//! below the eyes (the underside of the nose, the lip line and the shadow
//! under the chin all face down, away from the light).
//!
//! The mesh's landmarks are the features nearest the reference's, so a mesh with a
//! faint mouth reports the faint mouth near where the reference has one, not
//! a crease somewhere else. Each landmark carries a strength (the contrast it
//! was found with) so a guess on a featureless mesh reads as weak.

use crate::reference::count;

/// One landmark row and the contrast it was found with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub row: usize,
    pub strength: f64,
}

/// The eyes, nose base, mouth and chin rows in one image, top first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceRows {
    pub eyes: Option<Found>,
    pub nose: Option<Found>,
    pub mouth: Option<Found>,
    pub chin: Option<Found>,
}

impl FaceRows {
    /// The four landmarks with their names, top first.
    #[must_use]
    pub fn named(&self) -> [(&'static str, Option<Found>); 4] {
        [
            ("eyes", self.eyes),
            ("nose", self.nose),
            ("mouth", self.mouth),
            ("chin", self.chin),
        ]
    }
}

/// The weakest contrast that counts as a feature (brightness is 0 to 1).
const FAINT: f64 = 0.01;

/// Mean brightness of the middle strip and the darker quarter of the strips
/// either side of it, per row, smoothed over a few rows. `None` outside the
/// silhouette.
fn profiles(
    values: &[f64],
    inside: &[bool],
    cols: usize,
    rows: usize,
) -> (Vec<Option<f64>>, Vec<Option<f64>>) {
    let mut middle = vec![None; rows];
    let mut sides = vec![None; rows];
    for r in 0..rows {
        let row = |c: usize| inside[r * cols + c];
        let (Some(left), Some(right)) = ((0..cols).find(|c| row(*c)), (0..cols).rfind(|c| row(*c)))
        else {
            continue;
        };
        if right < left + 6 {
            continue;
        }
        let centre = count(left + right) / 2.0;
        let half = count(right - left) / 2.0;
        let (mut mid, mut side) = (Vec::new(), Vec::new());
        for c in left..=right {
            if !row(c) {
                continue;
            }
            let off = (count(c) - centre).abs() / half;
            if off < 0.12 {
                mid.push(values[r * cols + c]);
            } else if (0.2..=0.5).contains(&off) {
                side.push(values[r * cols + c]);
            }
        }
        if mid.is_empty() || side.is_empty() {
            continue;
        }
        side.sort_by(f64::total_cmp);
        middle[r] = Some(mid.iter().sum::<f64>() / count(mid.len()));
        sides[r] = side.get(side.len() / 4).copied();
    }
    let reach = (rows / 128).max(1);
    let smooth = |line: &[Option<f64>]| -> Vec<Option<f64>> {
        (0..rows)
            .map(|r| {
                line[r]?;
                let near: Vec<f64> = line[r.saturating_sub(reach)..(r + reach + 1).min(rows)]
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                Some(near.iter().sum::<f64>() / count(near.len()))
            })
            .collect()
    };
    (smooth(&middle), smooth(&sides))
}

/// Find the landmarks in one image. With a `guide` (the reference's rows),
/// each landmark is searched within a few rows of the guide's.
#[must_use]
pub fn face_rows(
    values: &[f64],
    inside: &[bool],
    cols: usize,
    rows: usize,
    guide: Option<&FaceRows>,
) -> FaceRows {
    let (middle, sides) = profiles(values, inside, cols, rows);
    let filled: Vec<usize> = (0..rows).filter(|r| middle[*r].is_some()).collect();
    let (Some(&top), Some(&bottom)) = (filled.first(), filled.last()) else {
        return FaceRows::default();
    };
    let near = rows * 3 / 20;
    let range_of = |guide_row: Option<Found>, fallback: (usize, usize)| match guide {
        Some(_) => guide_row.map(|g| (g.row.saturating_sub(near), (g.row + near).min(rows - 1))),
        None => Some(fallback),
    };

    // Eyes: bright middle, dark sides, in the upper part of the face.
    let eyes = range_of(
        guide.and_then(|g| g.eyes),
        (top + 1, top + (bottom - top) * 3 / 5),
    )
    .and_then(|(from, to)| {
        (from..=to)
            .filter_map(|r| Some((r, middle[r]? - sides[r]?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, contrast)| *contrast > FAINT)
            .map(|(row, strength)| Found { row, strength })
    });

    // Dark rows down the middle, below the eyes.
    let span = (rows / 20).max(2);
    let start = eyes.map_or(top, |e| e.row) + span;
    let dips: Vec<Found> = (start..rows.saturating_sub(1))
        .filter_map(|r| {
            let here = middle[r]?;
            let around: Vec<f64> = middle[r.saturating_sub(span)..(r + span + 1).min(rows)]
                .iter()
                .flatten()
                .copied()
                .collect();
            let lowest = around.iter().copied().fold(f64::INFINITY, f64::min);
            let depth = around.iter().sum::<f64>() / count(around.len()) - here;
            (here <= lowest && depth > FAINT).then_some(Found {
                row: r,
                strength: depth,
            })
        })
        .collect();
    let nearest = |from: usize, to: usize, want: usize, after: Option<Found>| {
        dips.iter()
            .filter(|d| d.row >= from && d.row <= to && after.is_none_or(|a| d.row > a.row))
            .copied()
            .min_by_key(|d| d.row.abs_diff(want))
    };
    let (nose, mouth, chin) = if let Some(g) = guide {
        let pick = |want: Option<Found>, after: Option<Found>| {
            let (from, to) = range_of(want, (0, 0))?;
            nearest(from, to, want?.row, after)
        };
        let nose = pick(g.nose, eyes);
        let mouth = pick(g.mouth, nose.or(eyes));
        let chin = pick(g.chin, mouth.or(nose).or(eyes));
        (nose, mouth, chin)
    } else {
        let mut three = dips.clone();
        three.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        three.truncate(3);
        three.sort_by_key(|d| d.row);
        (
            three.first().copied(),
            three.get(1).copied(),
            three.get(2).copied(),
        )
    };
    FaceRows {
        eyes,
        nose,
        mouth,
        chin,
    }
}
