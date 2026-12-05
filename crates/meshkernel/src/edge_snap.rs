//! Snapping a rough outline to the strongest edge in a reference image, so
//! the border a trace follows is the one the picture shows and not the one
//! picked by eye. Each point searches along the outline's local normal for
//! the largest luminance gradient, preferring the nearer of two similar
//! edges; the offsets are then smoothed along the outline so one noisy
//! point can't jump to a hair or a shadow. Points with no edge in reach
//! stay where they were, and the reply says how strong each edge was.

use genos_load::Image;

/// One snapped point.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapped {
    pub point: [f64; 2],
    /// Pixels moved along the normal.
    pub shift: f64,
    /// Gradient at the edge over the image's median gradient (0 when no edge).
    pub strength: f64,
}

/// Gradient magnitudes over an image, row by row.
struct Gradient {
    columns: usize,
    rows: usize,
    values: Vec<f64>,
}

/// The previous and next of `index` among `count`, wrapping when `closed`.
fn neighbours(index: usize, count: usize, closed: bool) -> (usize, usize) {
    if closed {
        ((index + count - 1) % count, (index + 1) % count)
    } else {
        (index.saturating_sub(1), (index + 1).min(count - 1))
    }
}

/// The index of the cell of width 1 holding `value`, within `0..limit`.
fn cell(value: f64, limit: usize) -> Option<usize> {
    if value < 0.0 {
        return None;
    }
    (0..limit)
        .rev()
        .find(|c| f64::from(u32::try_from(*c).unwrap_or(0)) <= value)
        .filter(|c| value < f64::from(u32::try_from(*c + 1).unwrap_or(u32::MAX)))
}

impl Gradient {
    /// Sobel over a 3 by 3 box blur of the luminance.
    fn of(image: &Image) -> Self {
        let columns = usize::try_from(image.width).unwrap_or(0);
        let rows = usize::try_from(image.height).unwrap_or(0);
        let luminance: Vec<f64> = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| {
                0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2])
            })
            .collect();
        // Three cells along an axis: before, here, after, held at the border.
        let trio = |at: usize, limit: usize| [at.saturating_sub(1), at, (at + 1).min(limit - 1)];
        let blurred: Vec<f64> = (0..columns * rows)
            .map(|at| {
                let (across_at, down_at) = (trio(at % columns, columns), trio(at / columns, rows));
                down_at
                    .iter()
                    .flat_map(|row| across_at.iter().map(move |col| (*row, *col)))
                    .map(|(row, col)| luminance[row * columns + col])
                    .sum::<f64>()
                    / 9.0
            })
            .collect();
        let values = (0..columns * rows)
            .map(|at| {
                let (across_at, down_at) = (trio(at % columns, columns), trio(at / columns, rows));
                let near =
                    |col: usize, row: usize| blurred[down_at[row] * columns + across_at[col]];
                let across = near(2, 0) + 2.0 * near(2, 1) + near(2, 2)
                    - near(0, 0)
                    - 2.0 * near(0, 1)
                    - near(0, 2);
                let down = near(0, 2) + 2.0 * near(1, 2) + near(2, 2)
                    - near(0, 0)
                    - 2.0 * near(1, 0)
                    - near(2, 0);
                across.hypot(down)
            })
            .collect();
        Self {
            columns,
            rows,
            values,
        }
    }

    fn at(&self, point: [f64; 2]) -> f64 {
        match (
            cell(point[0].round(), self.columns),
            cell(point[1].round(), self.rows),
        ) {
            (Some(col), Some(row)) => self.values[row * self.columns + col],
            _ => 0.0,
        }
    }

    fn median(&self) -> f64 {
        let mut sorted = self.values.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() / 2].max(1e-6)
    }
}

/// The unit normal at each point, from its neighbours.
fn normals_of(points: &[[f64; 2]], closed: bool) -> Vec<[f64; 2]> {
    (0..points.len())
        .map(|index| {
            let (before, after) = neighbours(index, points.len(), closed);
            let (dx, dy) = (
                points[after][0] - points[before][0],
                points[after][1] - points[before][1],
            );
            let length = dx.hypot(dy).max(1e-9);
            [-dy / length, dx / length]
        })
        .collect()
}

/// Snap each of `points` (pixels; an open line, or closed when `closed`) to
/// the strongest edge within `search` pixels along its normal.
///
/// # Errors
/// Fewer than two points, or a search of less than one pixel.
pub fn snap_to_edges(
    image: &Image,
    points: &[[f64; 2]],
    search: f64,
    closed: bool,
) -> Result<Vec<Snapped>, String> {
    if points.len() < 2 {
        return Err("snapping needs at least two points".into());
    }
    if search < 1.0 {
        return Err("search is at least 1 pixel".into());
    }
    let grad = Gradient::of(image);
    let median = grad.median();
    let count = points.len();
    let normals = normals_of(points, closed);
    let along = |index: usize, distance: f64| {
        grad.at([
            points[index][0] + normals[index][0] * distance,
            points[index][1] + normals[index][1] * distance,
        ])
    };
    let reach = search.ceil();
    let mut offsets = vec![0.0; count];
    let mut strengths = vec![0.0; count];
    for index in 0..count {
        let (mut best, mut distance) = ((0.0, 0.0), -reach);
        while distance <= reach {
            let score = along(index, distance) * (1.0 - 0.35 * distance.abs() / search);
            if score > best.1 {
                best = (distance, score);
            }
            distance += 1.0;
        }
        let peak = along(index, best.0);
        if peak / median >= 2.0 {
            // The edge is a ridge a few pixels wide: take its centre.
            let (mut sum, mut weight) = (0.0, 0.0);
            for step in [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0] {
                let value = along(index, best.0 + step);
                if value > 0.5 * peak {
                    sum += (best.0 + step) * value;
                    weight += value;
                }
            }
            offsets[index] = sum / weight;
            strengths[index] = peak / median;
        }
    }
    // A median with the neighbours that face the same way, so a noisy point
    // can't jump to a hair; across a corner each keeps its own.
    let smooth: Vec<f64> = (0..count)
        .map(|index| {
            if strengths[index] == 0.0 {
                return 0.0;
            }
            let mut group = vec![offsets[index]];
            let (before, after) = neighbours(index, count, closed);
            for other in [before, after] {
                let facing =
                    normals[index][0] * normals[other][0] + normals[index][1] * normals[other][1];
                if strengths[other] > 0.0 && facing > 0.85 {
                    group.push(offsets[other]);
                }
            }
            group.sort_by(f64::total_cmp);
            group[group.len() / 2]
        })
        .collect();
    Ok((0..count)
        .map(|index| Snapped {
            point: [
                points[index][0] + normals[index][0] * smooth[index],
                points[index][1] + normals[index][1] * smooth[index],
            ],
            shift: smooth[index],
            strength: strengths[index],
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bright rectangle, x 40..120 and y 30..70, on a dark ground, with
    /// deterministic noise of the given amplitude.
    fn picture(noise: u32) -> Image {
        let (w, h) = (160_u32, 100_u32);
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let inside = (40..120).contains(&x) && (30..70).contains(&y);
                let wobble = noise * ((x * 7 + y * 13) % 11) / 10;
                let v =
                    u8::try_from((if inside { 200 } else { 40 } + wobble).min(255)).unwrap_or(255);
                pixels.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Image {
            width: w,
            height: h,
            pixels,
        }
    }

    /// The rectangle's outline walked clockwise, with every point off the
    /// true edge by `off` pixels outward.
    fn rough(off: f64) -> Vec<[f64; 2]> {
        let (l, r, t, b) = (40.0 - off, 120.0 + off, 30.0 - off, 70.0 + off);
        vec![
            [l, 50.0],
            [l, t],
            [60.0, t],
            [80.0, t],
            [100.0, t],
            [r, t],
            [r, 40.0],
            [r, 50.0],
            [r, 60.0],
            [r, b],
            [100.0, b],
            [80.0, b],
            [60.0, b],
            [l, b],
            [l, 60.0],
            [l, 40.0],
        ]
    }

    fn worst(snapped: &[Snapped]) -> f64 {
        snapped
            .iter()
            .map(|s| {
                let [x, y] = s.point;
                let dx = if (x - 40.0).abs() < (x - 120.0).abs() {
                    (x - 40.0).abs()
                } else {
                    (x - 120.0).abs()
                };
                let dy = if (y - 30.0).abs() < (y - 70.0).abs() {
                    (y - 30.0).abs()
                } else {
                    (y - 70.0).abs()
                };
                dx.min(dy)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn points_off_the_edge_land_on_it_either_side() {
        for off in [-6.0, -3.0, 3.0, 6.0] {
            let snapped = snap_to_edges(&picture(0), &rough(off), 10.0, true).unwrap_or_default();
            assert!(
                worst(&snapped) < 1.6,
                "off {off}: {} {snapped:?}",
                worst(&snapped)
            );
        }
    }

    #[test]
    fn noise_does_not_pull_the_snap_off_the_edge() {
        let snapped = snap_to_edges(&picture(30), &rough(4.0), 10.0, true).unwrap_or_default();
        assert!(worst(&snapped) < 2.0, "{}", worst(&snapped));
    }

    #[test]
    fn a_point_with_no_edge_in_reach_stays_put_and_says_so() {
        let snapped = snap_to_edges(
            &picture(0),
            &[[5.0, 85.0], [20.0, 90.0], [40.0, 92.0]],
            4.0,
            false,
        )
        .unwrap_or_default();
        assert!(
            snapped.iter().all(|s| s.shift == 0.0 && s.strength == 0.0),
            "{snapped:?}"
        );
    }

    #[test]
    fn the_stronger_edge_wins_over_a_nearer_faint_one() {
        let (w, h) = (100_u32, 40_u32);
        let mut pixels = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                let v = if x < 40 {
                    100
                } else if x < 45 {
                    110
                } else {
                    230
                };
                pixels.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let image = Image {
            width: w,
            height: h,
            pixels,
        };
        let line: Vec<[f64; 2]> = (5..35).step_by(5).map(|y| [38.0, f64::from(y)]).collect();
        let snapped = snap_to_edges(&image, &line, 12.0, false).unwrap_or_default();
        assert!(
            snapped.iter().all(|s| (s.point[0] - 44.5).abs() < 2.5),
            "{snapped:?}"
        );
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(snap_to_edges(&picture(0), &[[1.0, 1.0]], 5.0, false).is_err());
        assert!(snap_to_edges(&picture(0), &rough(0.0), 0.5, true).is_err());
    }

    /// A soft, low-contrast photo: the edge ramps over 12 pixels between
    /// 100 and 130, with noise of 12 levels on top.
    fn soft_photo() -> Image {
        let (width, height) = (160_u32, 100_u32);
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let base = 100 + x.saturating_sub(74).min(12) * 30 / 12;
                let value = u8::try_from(base + (x * 7 + y * 13) % 12).unwrap_or(255);
                pixels.extend_from_slice(&[value, value, value, 255]);
            }
        }
        Image {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn a_soft_low_contrast_edge_is_found_near_its_middle_or_left_alone() {
        let line: Vec<[f64; 2]> = (10..90).step_by(10).map(|y| [68.0, f64::from(y)]).collect();
        let snapped = snap_to_edges(&soft_photo(), &line, 14.0, false).unwrap_or_default();
        for found in snapped.iter().filter(|s| s.strength > 0.0) {
            assert!((found.point[0] - 80.0).abs() < 4.5, "{found:?}");
        }
        assert!(
            snapped.iter().filter(|s| s.strength > 0.0).count() >= 6,
            "a soft edge was missed: {snapped:?}"
        );
    }
}
