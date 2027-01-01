use crate::{image, number, Result};
use std::path::Path;
#[derive(Clone, Debug)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f64>,
}
#[must_use]
pub fn luma(p: &[u8]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}
#[must_use]
pub fn linear(p: &[u8]) -> f64 {
    let channel = |code: u8| {
        let x = f64::from(if code >= 199 { 198 } else { code }) / 255.;
        let k = ((x - 0.64) / 0.14).clamp(0., 0.999);
        if x <= 0.64 {
            x
        } else {
            0.64 + 1.1 * k / (1. - k)
        }
    };
    0.2126 * channel(p[0]) + 0.7152 * channel(p[1]) + 0.0722 * channel(p[2])
}
#[must_use]
pub fn ceiling(p: &[u8]) -> f64 {
    f64::from(p[..3].iter().any(|&x| x >= 198))
}
#[must_use]
pub fn depth(p: &[u8]) -> f64 {
    50. * (1. - f64::from(p[0]) / 255.)
}
impl Frame {
    pub fn make(w: usize, h: usize, f: impl Fn(usize, usize) -> f64) -> Self {
        Self {
            w,
            h,
            v: (0..w * h).map(|i| f(i % w, i / w)).collect(),
        }
    }
    pub fn from_rgb(im: &genos_load::Image, f: impl Fn(&[u8]) -> f64) -> Self {
        Self {
            w: usize::try_from(im.width).unwrap_or(0),
            h: usize::try_from(im.height).unwrap_or(0),
            v: im.pixels.as_chunks::<4>().0.iter().map(|p| f(p)).collect(),
        }
    }
    /// # Errors
    /// The source image cannot be read or decoded.
    pub fn load(path: &Path, f: impl Fn(&[u8]) -> f64) -> Result<Self> {
        Ok(Self::from_rgb(&image(path)?, f))
    }
    /// # Errors
    /// The display frame cannot be read or decoded.
    pub fn display(path: &Path) -> Result<Self> {
        Self::load(path, |p| luma(p) / 255.)
    }
    #[must_use]
    pub fn at(&self, x: usize, y: usize) -> f64 {
        self.v[y * self.w + x]
    }
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }
    #[must_use]
    pub fn resize(&self, target: &Self, nearest: bool) -> Self {
        if self.size() == target.size() {
            return self.clone();
        }
        let axis = |src: usize, dst: usize| -> Vec<Vec<(usize, f64)>> {
            (0..dst)
                .map(|i| {
                    let centre = (2 * i + 1) * src / (2 * dst);
                    if nearest {
                        return vec![(centre, 1.)];
                    }
                    let pos = (number(i) + 0.5) * number(src) / number(dst) - 0.5;
                    let radius = src.div_ceil(dst) + 1;
                    let mut weights: Vec<_> = (centre.saturating_sub(radius)
                        ..(centre + radius + 1).min(src))
                        .map(|j| {
                            (
                                j,
                                (1. - (number(j) - pos).abs()
                                    / (number(src) / number(dst)).max(1.))
                                .max(0.),
                            )
                        })
                        .filter(|(_, w)| *w > 0.)
                        .collect();
                    let sum: f64 = weights.iter().map(|(_, w)| w).sum();
                    for (_, w) in &mut weights {
                        *w /= sum;
                    }
                    weights
                })
                .collect()
        };
        let xs = axis(self.w, target.w);
        let ys = axis(self.h, target.h);
        Self::make(target.w, target.h, |x, y| {
            ys[y]
                .iter()
                .map(|&(j, b)| b * xs[x].iter().map(|&(i, a)| a * self.at(i, j)).sum::<f64>())
                .sum::<f64>()
        })
    }
    #[must_use]
    pub fn mid(&self) -> Self {
        Self::make(self.w - self.w / 4 * 2, self.h - self.h / 4 * 2, |x, y| {
            self.at(x + self.w / 4, y + self.h / 4)
        })
    }
    #[must_use]
    pub fn tiles(&self, t: usize) -> Self {
        Self::make(self.w / t, self.h / t, |x, y| {
            let mut sum = 0.;
            for j in y * t..(y + 1) * t {
                for i in x * t..(x + 1) * t {
                    sum += self.at(i, j);
                }
            }
            sum / number(t * t)
        })
    }
    #[must_use]
    /// # Panics
    /// The two frames differ in size.
    pub fn diff(&self, other: &Self, absolute: bool) -> Self {
        assert_eq!(self.size(), other.size(), "frame size changed");
        Self::make(self.w, self.h, |x, y| {
            let d = self.at(x, y) - other.at(x, y);
            if absolute {
                d.abs()
            } else {
                d
            }
        })
    }
}
#[must_use]
pub fn error(
    live: &Frame,
    reference: &Frame,
    dist: Option<&Frame>,
    mask: &Frame,
    sky: bool,
) -> (f64, f64) {
    let mut l = live.resize(reference, false);
    let mut r = reference.clone();
    if !sky {
        for (i, &blocked) in mask.v.iter().enumerate() {
            if blocked > 0. {
                l.v[i] = 0.;
                r.v[i] = 0.;
            }
        }
    }
    let distance = dist.map(|x| x.resize(reference, true).tiles(2));
    let blocked = mask.tiles(2);
    let l = l.tiles(2);
    let r = r.tiles(2);
    let (mut near, mut total, mut plain, mut sum) = (0., 1e-6, 0., 1e-6);
    for (i, &v) in r.v.iter().enumerate() {
        if sky && blocked.v[i] >= 0.5 {
            continue;
        }
        let diff = (l.v[i] - v).abs();
        let w = distance.as_ref().map_or(1., |a| 1. / a.v[i].max(0.5));
        near += w * diff;
        total += w * v;
        plain += diff;
        sum += v;
    }
    (near / total, plain / sum)
}
