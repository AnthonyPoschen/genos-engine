//! Gross-form fidelity: overlap of a region's mesh silhouette against the
//! reference outline in one view, plus width, height and thickness ratios.
//! Opt-in and region-scoped: a check without an outline is not applicable.
//! Subject-agnostic: the same evaluator measures a mouth or a panel.

use std::collections::BTreeMap;

use genos_json::Value;

use super::core::{num, text};
use super::vec3_of;
use super::{Cannot, Evaluator, Region, Verdict};
use crate::outline_fit::faces_within;
use crate::shade::Camera;
use crate::vec3::V3;
use crate::Mesh;

pub const KINDS: &[&str] = &["outline_fit"];

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    if kind != "outline_fit" {
        return Ok(None);
    }
    Ok(Some(Box::new(OutlineFit {
        outline: points(params.get("outline"))?,
        yaw: optional_num(params, "yaw")?,
        pitch: optional_num(params, "pitch")?,
        center: params.get("center").and_then(vec3_of),
        radius: optional_num(params, "radius")?,
        grid: optional_count(params, "grid", 256)?,
        min_iou: num(params, "min_iou", 0.8)?,
        max_ratio_off: num(params, "max_ratio_off", 0.1)?,
        faces: text(params, "faces", "region")?.to_owned(),
    })))
}

fn optional_num(params: &Value, key: &str) -> Result<Option<f64>, String> {
    match params.get(key) {
        None => Ok(None),
        Some(v) => v.as_f64().map(Some).ok_or(format!("{key} is a number")),
    }
}

fn optional_count(params: &Value, key: &str, default: usize) -> Result<usize, String> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => {
            let n = v.as_u64().ok_or(format!("{key} is a count"))?;
            Ok(usize::try_from(n).unwrap_or(default))
        }
    }
}

/// A list of `[x, y]` points, or empty when the key is missing.
pub(crate) fn points(v: Option<&Value>) -> Result<Vec<[f64; 2]>, String> {
    let Some(v) = v else {
        return Ok(Vec::new());
    };
    let list = v.as_array().ok_or("outline is a list of [x, y] points")?;
    list.iter()
        .map(|p| match p.as_array() {
            Some([x, y]) => Ok([
                x.as_f64().ok_or("outline is a list of [x, y] points")?,
                y.as_f64().ok_or("outline is a list of [x, y] points")?,
            ]),
            _ => Err("outline is a list of [x, y] points".into()),
        })
        .collect()
}

/// Gross form of one region in one view.
pub struct OutlineFit {
    pub outline: Vec<[f64; 2]>,
    /// `None` means "use the region's view".
    pub yaw: Option<f64>,
    pub pitch: Option<f64>,
    pub center: Option<V3>,
    pub radius: Option<f64>,
    pub grid: usize,
    pub min_iou: f64,
    pub max_ratio_off: f64,
    /// `region` (faces of the grade region) or `lasso` (faces inside the
    /// outline, first along the view).
    pub faces: String,
}

fn off(ratio: f64, allowed: f64) -> bool {
    (ratio - 1.0).abs() > allowed
}

impl Evaluator for OutlineFit {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let outline = if self.outline.len() >= 3 {
            self.outline.clone()
        } else if region.outline.len() >= 3 {
            region.outline.clone()
        } else {
            return Err(Cannot::Unmet(
                "outline_fit needs a reference outline of at least three points".into(),
            ));
        };
        let yaw = self.yaw.unwrap_or(region.yaw);
        let pitch = self.pitch.unwrap_or(region.pitch);
        let center = self
            .center
            .or(region.view_center)
            .or_else(|| region.ball.map(|(c, _)| c));
        let radius = self
            .radius
            .or(region.view_radius)
            .or_else(|| region.ball.map(|(_, r)| r));
        let camera = if let (Some(center), Some(radius)) = (center, radius) {
            Camera {
                yaw,
                pitch,
                center,
                extent: radius,
            }
        } else {
            let ids = region.vertices(mesh).unwrap_or_default();
            let mut framed = mesh.frame(&ids, yaw, pitch);
            if let Some(c) = center {
                framed.center = c;
            }
            if let Some(r) = radius {
                framed.extent = r;
            }
            framed
        };
        let radius = camera.extent;
        let region_faces = faces_within(mesh, &region.vertices(mesh)?);
        let faces = match self.faces.as_str() {
            "region" => region_faces,
            "lasso" => {
                let mut picked = mesh.lasso_faces(&camera, &outline);
                if !region.parts.is_empty() || region.ball.is_some() || !region.exclude.is_empty() {
                    picked.retain(|f| region_faces.contains(f));
                }
                picked
            }
            other => {
                return Err(Cannot::Failed(format!(
                    "faces is region or lasso, not {other}"
                )));
            }
        };
        if faces.is_empty() {
            return Err(Cannot::Unmet(
                "outline_fit needs faces in the region (or a lasso that catches some)".into(),
            ));
        }
        let fit = mesh
            .outline_fit(&camera, radius, &outline, &faces, self.grid)
            .map_err(|why| {
                if why.contains("none of the faces") || why.contains("covers no part") {
                    Cannot::Unmet(why)
                } else {
                    Cannot::Failed(why)
                }
            })?;
        let ratio_off = [
            ("width", fit.width_ratio),
            ("height", fit.height_ratio),
            ("thickness", fit.thickness_ratio),
        ]
        .into_iter()
        .filter(|(_, r)| off(*r, self.max_ratio_off))
        .map(|(n, r)| format!("{n} {r:.3}"))
        .collect::<Vec<_>>();
        let flagged = fit.iou < self.min_iou || !ratio_off.is_empty();
        let note = if flagged {
            let extra = if ratio_off.is_empty() {
                String::new()
            } else {
                format!("; {}", ratio_off.join(", "))
            };
            format!(
                "IoU {:.3} (min {:.3}), width {:.3}, height {:.3}, thickness {:.3}{extra}",
                fit.iou, self.min_iou, fit.width_ratio, fit.height_ratio, fit.thickness_ratio
            )
        } else {
            format!(
                "IoU {:.3} against the outline (min {:.3}); width {:.3}, height {:.3}, thickness {:.3}",
                fit.iou, self.min_iou, fit.width_ratio, fit.height_ratio, fit.thickness_ratio
            )
        };
        Ok(Verdict {
            flagged,
            readings: vec![
                ("iou".into(), fit.iou),
                ("width_ratio".into(), fit.width_ratio),
                ("height_ratio".into(), fit.height_ratio),
                ("thickness_ratio".into(), fit.thickness_ratio),
                ("area_ratio".into(), fit.area_ratio),
                ("offset_right".into(), fit.offset[0]),
                ("offset_up".into(), fit.offset[1]),
            ],
            note,
        })
    }
}
