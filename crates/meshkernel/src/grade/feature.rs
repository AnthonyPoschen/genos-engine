//! Per-feature grading: close renders of one region from three angles under
//! a raking light, compared with reference crops by the direction of their
//! edges (a gradient-orientation histogram), so a good outline cannot hide a
//! bad eye. References are photo crops (one view) and crops of the same
//! region on a known-good mesh (rendered at the same angles and light).
//!
//! The comparison is of edge structure only: a clay render and a photo
//! differ in colour, texture and lighting, so the score is a coarse
//! similarity, not a judgement of quality. Validation decides how far to
//! trust it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use genos_json::Value;

use super::core::num;
use super::{vec3_of, Cannot, Evaluator, Region, Verdict};
use crate::reference::count;
use crate::shade::Camera;
use crate::vec3::{add, dot, length, scale, sub, unit, V3};
use crate::Mesh;

pub const KINDS: &[&str] = &["feature_match"];

/// Image side in pixels for every comparison.
const SIDE: usize = 96;
/// Cells across and down, and orientation bins per cell.
const CELLS: usize = 4;
const BINS: usize = 8;

/// One reference crop.
#[derive(Clone, Debug, PartialEq)]
enum Crop {
    Photo {
        path: PathBuf,
        rect: Option<[usize; 4]>,
        yaw: f64,
    },
    Good {
        path: PathBuf,
        center: V3,
        radius: f64,
        yaw: f64,
    },
}

pub struct FeatureMatch {
    crops: Vec<Crop>,
    /// The direction the feature faces, degrees about +y (0 is +z).
    yaw: f64,
    angles: Vec<f64>,
    min_score: f64,
    /// Half the frame, as a multiple of the region's radius.
    zoom: f64,
}

fn rel(root: &Path, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    if kind != "feature_match" {
        return Ok(None);
    }
    let root = PathBuf::from(
        params
            .get("root")
            .and_then(Value::as_str)
            .unwrap_or("/workspace/ge-eval"),
    );
    let mut crops = Vec::new();
    for c in params
        .get("references")
        .and_then(Value::as_array)
        .ok_or("feature_match lists references")?
    {
        let yaw = c.get("yaw").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(p) = c.get("photo").and_then(Value::as_str) {
            let rect = match c.get("crop").and_then(Value::as_array) {
                Some(r) => {
                    let n: Vec<usize> = r
                        .iter()
                        .filter_map(Value::as_u64)
                        .filter_map(|x| usize::try_from(x).ok())
                        .collect();
                    Some(
                        n.try_into()
                            .map_err(|_| "crop is [x, y, w, h]".to_owned())?,
                    )
                }
                None => None,
            };
            crops.push(Crop::Photo {
                path: rel(&root, p),
                rect,
                yaw,
            });
        } else if let Some(p) = c.get("good").and_then(Value::as_str) {
            crops.push(Crop::Good {
                path: rel(&root, p),
                center: c
                    .get("center")
                    .and_then(vec3_of)
                    .ok_or("a good crop needs center")?,
                radius: c
                    .get("radius")
                    .and_then(Value::as_f64)
                    .ok_or("a good crop needs radius")?,
                yaw,
            });
        } else {
            return Err("a reference is {photo, crop, yaw} or {good, center, radius, yaw}".into());
        }
    }
    let angles = params.get("angles").and_then(Value::as_array).map_or_else(
        || vec![-30.0, 0.0, 30.0],
        |a| a.iter().filter_map(Value::as_f64).collect(),
    );
    Ok(Some(Box::new(FeatureMatch {
        crops,
        yaw: num(params, "yaw", 0.0)?,
        angles,
        min_score: num(params, "min_score", 0.6)?,
        zoom: num(params, "zoom", 1.2)?,
    })))
}

/// Good meshes, loaded once per process.
fn good_mesh(path: &Path) -> Result<Mesh, Cannot> {
    static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, Mesh>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut held = cache
        .lock()
        .map_err(|_| Cannot::Failed("mesh cache poisoned".into()))?;
    if let Some(m) = held.get(path) {
        return Ok(m.clone());
    }
    if !path.exists() {
        return Err(Cannot::Unmet(format!("no good mesh at {}", path.display())));
    }
    let mesh = if path.extension().is_some_and(|e| e == "json") {
        std::fs::read_to_string(path)
            .map_err(|e| Cannot::Failed(e.to_string()))
            .and_then(|t| Mesh::load_text(&t).map_err(Cannot::Failed))?
    } else {
        crate::import::gltf(path, 0.0).map_err(Cannot::Failed)?
    };
    held.insert(path.to_path_buf(), mesh.clone());
    Ok(mesh)
}

/// The region of `mesh` around `center`, lit from the upper side so relief
/// throws long shadows-in-shading: brightness per pixel, 0 off the mesh.
#[must_use]
pub fn raking(mesh: &Mesh, center: V3, extent: f64, yaw: f64) -> Vec<f64> {
    let camera = Camera {
        yaw,
        pitch: 0.0,
        center,
        extent,
    };
    let (right, up, toward) = camera.axes();
    let light = unit(add(
        add(scale(right, -0.8), scale(up, 0.45)),
        scale(toward, 0.35),
    ))
    .unwrap_or(toward);
    let shaded = mesh.shade(&camera, SIDE, false);
    (0..SIDE * SIDE)
        .map(|i| {
            if shaded.covered[i] {
                0.08 + 0.92 * dot(shaded.normal[i], light).max(0.0)
            } else {
                0.0
            }
        })
        .collect()
}

fn photo(path: &Path, rect: Option<[usize; 4]>) -> Result<Vec<f64>, Cannot> {
    let bytes =
        std::fs::read(path).map_err(|e| Cannot::Unmet(format!("{}: {e}", path.display())))?;
    let image = genos_load::decode_image(&bytes).map_err(|e| Cannot::Failed(format!("{e:?}")))?;
    let (w, h) = (
        usize::try_from(image.width).unwrap_or(0),
        usize::try_from(image.height).unwrap_or(0),
    );
    let [x0, y0, cw, ch] = rect.unwrap_or_else(|| {
        let side = w.min(h);
        [(w - side) / 2, (h - side) / 2, side, side]
    });
    if cw == 0 || ch == 0 || x0 + cw > w || y0 + ch > h {
        return Err(Cannot::Failed(format!("crop outside the {w}x{h} image")));
    }
    let luma = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let px = |k: usize| f64::from(image.pixels.get(i + k).copied().unwrap_or(0));
        (0.3 * px(0) + 0.6 * px(1) + 0.1 * px(2)) / 255.0
    };
    Ok((0..SIDE * SIDE)
        .map(|i| {
            let (r, c) = (i / SIDE, i % SIDE);
            let (ya, yb) = (
                y0 + r * ch / SIDE,
                (y0 + (r + 1) * ch / SIDE).max(y0 + r * ch / SIDE + 1),
            );
            let (xa, xb) = (
                x0 + c * cw / SIDE,
                (x0 + (c + 1) * cw / SIDE).max(x0 + c * cw / SIDE + 1),
            );
            let mut sum = 0.0;
            for y in ya..yb.min(h) {
                for x in xa..xb.min(w) {
                    sum += luma(x, y);
                }
            }
            sum / count((yb - ya) * (xb - xa))
        })
        .collect())
}

/// Gradient-orientation histogram: per cell, edge strength by direction
/// (sign ignored), each cell normalised so only the pattern counts.
#[must_use]
pub fn descriptor(image: &[f64]) -> Vec<f64> {
    let at = |x: usize, y: usize| image[y.min(SIDE - 1) * SIDE + x.min(SIDE - 1)];
    let mut out = vec![0.0; CELLS * CELLS * BINS];
    for y in 1..SIDE - 1 {
        for x in 1..SIDE - 1 {
            let gx = at(x + 1, y) - at(x - 1, y);
            let gy = at(x, y + 1) - at(x, y - 1);
            let mag = gx.hypot(gy);
            if mag < 1e-4 {
                continue;
            }
            let angle = gy.atan2(gx).rem_euclid(std::f64::consts::PI);
            let share = angle / std::f64::consts::PI;
            let bin = (0..BINS)
                .rfind(|b| count(*b) / count(BINS) <= share)
                .unwrap_or(0);
            let cell = (y * CELLS / SIDE) * CELLS + x * CELLS / SIDE;
            out[cell * BINS + bin] += mag;
        }
    }
    for cell in out.chunks_mut(BINS) {
        let n = cell.iter().map(|v| v * v).sum::<f64>().sqrt();
        if n > 1e-9 {
            for v in cell.iter_mut() {
                *v /= n;
            }
        }
    }
    out
}

fn cosine(a: &[f64], b: &[f64]) -> f64 {
    let (na, nb) = (
        a.iter().map(|v| v * v).sum::<f64>().sqrt(),
        b.iter().map(|v| v * v).sum::<f64>().sqrt(),
    );
    if na < 1e-12 || nb < 1e-12 {
        return 0.0;
    }
    a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>() / (na * nb)
}

impl Evaluator for FeatureMatch {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let ids = region.vertices(mesh)?;
        let pts: Vec<V3> = ids
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        let (center, radius) = if let Some((c, r)) = region.ball {
            (c, r)
        } else {
            let c = scale(
                pts.iter().fold([0.0; 3], |a, p| add(a, *p)),
                1.0 / count(pts.len().max(1)),
            );
            (
                c,
                pts.iter().map(|p| length(sub(*p, c))).fold(0.0, f64::max) * 2.0,
            )
        };
        let mine: BTreeMap<i64, Vec<f64>> = self
            .angles
            .iter()
            .map(|a| {
                (
                    key(*a),
                    descriptor(&raking(mesh, center, radius * self.zoom, self.yaw + a)),
                )
            })
            .collect();
        let (mut photo_scores, mut good_scores) = (Vec::new(), Vec::new());
        for crop in &self.crops {
            match crop {
                Crop::Photo { path, rect, yaw } => {
                    let theirs = descriptor(&photo(path, *rect)?);
                    let Some(own) = mine.get(&key(*yaw)).or_else(|| mine.values().next()) else {
                        continue;
                    };
                    photo_scores.push(cosine(own, &theirs));
                }
                Crop::Good {
                    path,
                    center: gc,
                    radius: gr,
                    yaw,
                } => {
                    let good = good_mesh(path)?;
                    for a in &self.angles {
                        let theirs = descriptor(&raking(&good, *gc, gr * self.zoom, yaw + a));
                        if let Some(own) = mine.get(&key(*a)) {
                            good_scores.push(cosine(own, &theirs));
                        }
                    }
                }
            }
        }
        let mean = |v: &[f64]| {
            if v.is_empty() {
                None
            } else {
                Some(v.iter().sum::<f64>() / count(v.len()))
            }
        };
        let (p, g) = (mean(&photo_scores), mean(&good_scores));
        let score = match (p, g) {
            (Some(p), Some(g)) => f64::midpoint(p, g),
            (Some(s), None) | (None, Some(s)) => s,
            (None, None) => {
                return Err(Cannot::Unmet("no reference crop could be compared".into()))
            }
        };
        let mut readings = vec![("score".to_owned(), score)];
        readings.extend(p.map(|v| ("photo".to_owned(), v)));
        readings.extend(g.map(|v| ("good_mesh".to_owned(), v)));
        Ok(Verdict {
            flagged: score < self.min_score,
            readings,
            note: format!(
                "edge-direction match {score:.3} (photo {}, good mesh {}; min {})",
                p.map_or("-".into(), |v| format!("{v:.3}")),
                g.map_or("-".into(), |v| format!("{v:.3}")),
                self.min_score
            ),
        })
    }
}

/// An angle as a whole-degree key.
fn key(a: f64) -> i64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a whole-degree map key"
    )]
    let k = a.round() as i64;
    k
}
