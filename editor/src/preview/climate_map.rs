//! Camera-centred, north-up view of a 256 metre climate survey.
use super::{ScreenQuad, ScreenRect};
const SIDE: i16 = 25;
const MISSING: [f32; 3] = [0.91, 0.16, 0.58];
const INK: [f32; 3] = [0.06, 0.11, 0.15];
const WHITE: [f32; 3] = [0.96, 0.99, 1.];

/// A snapshot of the 6.4 km around one detail cell. The project chooses
/// the measured quantity and refreshes when the centre or source changes.
pub struct ClimateMap {
    centre: [i32; 2],
    label: String,
    unit: String,
    values: Vec<Option<f32>>,
    low: f32,
    high: f32,
}

impl ClimateMap {
    /// Return None from the sampler where no surveyed value exists.
    pub fn sample(
        centre: [i32; 2],
        label: &str,
        unit: &str,
        mut measure: impl FnMut([i32; 2]) -> Option<f32>,
    ) -> Self {
        let mut values = Vec::new();
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for z in 0..SIDE {
            for x in 0..SIDE {
                let at = |n: i32, i: i16| n.checked_add(i32::from(i - SIDE / 2));
                let value = at(centre[0], x)
                    .zip(at(centre[1], z))
                    .and_then(|(east, south)| measure([east, south]))
                    .filter(|v| v.is_finite());
                if let Some(v) = value {
                    low = low.min(v);
                    high = high.max(v);
                }
                values.push(value);
            }
        }
        // Percentages have a natural scale. A uniform 100% region and
        // a uniform 0% region must remain distinguishable on the map.
        if unit == "%" && low >= 0. && high <= 100. && low <= high {
            (low, high) = (0., 100.);
        }
        Self {
            centre,
            label: label.into(),
            unit: unit.into(),
            values,
            low,
            high,
        }
    }

    #[must_use]
    pub fn centre(&self) -> [i32; 2] {
        self.centre
    }

    fn color(&self, value: Option<f32>) -> [f32; 3] {
        let Some(v) = value else { return MISSING };
        let t = if self.high > self.low {
            (v - self.low) / (self.high - self.low)
        } else {
            0.5
        };
        let blue = [0.08, 0.22, 0.51];
        let sand = [1., 0.78, 0.32];
        std::array::from_fn(|i| blue[i] + t * (sand[i] - blue[i]))
    }

    pub(crate) fn quads(&self, viewport: [f32; 2]) -> Vec<ScreenQuad> {
        self.draw(viewport)
            .into_iter()
            .map(|r| ScreenQuad {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                color: r.color,
                alpha: 1.,
                radius: 0.,
                uv: None,
            })
            .collect()
    }

    fn draw(&self, [width, height]: [f32; 2]) -> Vec<ScreenRect> {
        let mut out = Vec::new();
        let step = ((height - 168.) / f32::from(SIDE)).floor().min(11.);
        let span = f32::from(SIDE) * step;
        if step < 8. || width < span + 402. {
            return out;
        }
        let x = (width - span - 28.).floor();
        let y = 118.;
        out.push(ScreenRect {
            x: x - 10.,
            y: y - 34.,
            w: span + 20.,
            h: span + 96.,
            color: INK,
        });
        for i in 0..SIDE * SIDE {
            let v = self.values[usize::from(i.unsigned_abs())];
            out.push(ScreenRect {
                x: x + step * f32::from(i % SIDE),
                y: y + step * f32::from(i / SIDE),
                w: step,
                h: step,
                color: self.color(v),
            });
        }
        let mid = step * f32::from(SIDE / 2);
        for (pad, color) in [(2., INK), (1., WHITE)] {
            for d in [-pad, step + pad - 1.] {
                out.push(ScreenRect {
                    x: x + mid + d,
                    y: y + mid - pad,
                    w: 1.,
                    h: step + pad * 2.,
                    color,
                });
                out.push(ScreenRect {
                    x: x + mid - pad,
                    y: y + mid + d,
                    w: step + pad * 2.,
                    h: 1.,
                    color,
                });
            }
        }
        let mut text = |s: &str, left, top, color| {
            let (glyphs, length) = genos_ui::small_text(s, 0., 0., color);
            // Snap both ends of each pixel run to avoid broken strokes
            // when a long label has to fit on a narrow viewport.
            let scale = (span / length).min(2.);
            out.extend(glyphs.into_iter().map(|p| ScreenRect {
                x: left + (p.x * scale).round(),
                y: top + p.y * 2.,
                w: ((p.x + p.w) * scale).round() - (p.x * scale).round(),
                h: p.h * 2.,
                color: p.color,
            }));
        };
        let reading = self.values[self.values.len() / 2]
            .map_or_else(|| "NO DATA".into(), |v| format!("{v:.2} {}", self.unit));
        text(&format!("{}  {reading}", self.label), x, y - 24., WHITE);
        let bottom = y + span;
        if self.low <= self.high {
            text(
                &format!("{:.2} - {:.2} {}", self.low, self.high, self.unit),
                x,
                bottom + 10.,
                WHITE,
            );
        }
        text("N UP 6.4KM", x, bottom + 40., WHITE);
        text("NO DATA", x + span - 84., bottom + 40., MISSING);
        if self.low <= self.high {
            for i in 0..SIDE {
                let t = f32::from(i) / f32::from(SIDE - 1);
                out.push(ScreenRect {
                    x: x + step * f32::from(i),
                    y: bottom + 28.,
                    w: step,
                    h: 5.,
                    color: self.color(Some(self.low + t * (self.high - self.low))),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uniform_profile_weights_keep_the_same_scale() {
        let at = |value| ClimateMap::sample([0, 0], "Coast", "%", |_| Some(value));
        let empty = at(0.).quads([1280., 720.]);
        let full = at(100.).quads([1280., 720.]);
        assert_ne!(empty[1].color, full[1].color);
    }
    #[test]
    fn north_is_up_and_missing_cells_do_not_set_the_range() {
        let map = ClimateMap::sample([-317, 290], "Height", "m", |[x, z]| {
            match x.cmp(&-317) {
                std::cmp::Ordering::Less => None,
                std::cmp::Ordering::Greater => Some(f32::NAN),
                std::cmp::Ordering::Equal => Some(if z < 290 { 100. } else { 200. }),
            }
        });
        let rects = map.draw([1280., 720.]);
        let tile = |x: usize, z: usize| rects[1 + z * 25 + x];
        assert_eq!(map.centre(), [-317, 290]);
        assert_eq!((map.low, map.high), (100., 200.));
        assert_eq!(tile(11, 12).color, MISSING);
        assert_eq!(tile(13, 12).color, MISSING);
        assert!(tile(12, 11).y < tile(12, 12).y);
        assert_ne!(tile(12, 11).color, tile(12, 12).color);
    }
}
