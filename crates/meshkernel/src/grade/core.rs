//! The evaluators that wrap the kernel's existing measurements: surface
//! relief, the reference silhouette, and the reference shading.

use std::collections::BTreeMap;

use genos_json::Value;

use super::{Cannot, Evaluator, Region, Verdict};
use crate::reference::Window;
use crate::surface_quality::{Profile, Scope};
use crate::Mesh;

pub const KINDS: &[&str] = &["surface_quality", "silhouette", "detail"];

pub(crate) fn num(params: &Value, key: &str, default: f64) -> Result<f64, String> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v.as_f64().ok_or(format!("{key} is a number")),
    }
}

pub(crate) fn text<'a>(params: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v.as_str().ok_or(format!("{key} is text")),
    }
}

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    Ok(Some(match kind {
        "surface_quality" => Box::new(SurfaceQuality::from_params(params)?),
        "silhouette" => Box::new(Silhouette {
            reference: text(params, "reference", "front")?.to_owned(),
            min_iou: num(params, "min_iou", 0.9)?,
            window: window(params)?,
        }),
        "detail" => Box::new(Detail {
            reference: text(params, "reference", "front")?.to_owned(),
            min_gradient_ncc: num(params, "min_gradient_ncc", 0.5)?,
            min_detail_ratio: num(params, "min_detail_ratio", 0.6)?,
            max_detail_ratio: num(params, "max_detail_ratio", 1.6)?,
            window: window(params)?,
        }),
        _ => return Ok(None),
    }))
}

/// A part with no faces to draw is a precondition, not a failure.
fn drawn(why: String) -> Cannot {
    if why.contains("nothing to draw") {
        Cannot::Unmet(why)
    } else {
        Cannot::Failed(why)
    }
}

fn has_reference(mesh: &Mesh, name: &str) -> Result<(), Cannot> {
    if mesh.references.contains_key(name) {
        Ok(())
    } else {
        Err(Cannot::Unmet(format!("no reference called {name}")))
    }
}

fn window(params: &Value) -> Result<Window, String> {
    let mut out = Window::default();
    if let Some(rect) = params.get("window") {
        let corners: Vec<f64> = rect
            .as_array()
            .unwrap_or(&[])
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        out.rect = corners
            .try_into()
            .map_err(|_| "window is four numbers".to_owned())?;
    }
    Ok(out)
}

/// `surface_quality` over the region: flagged when it fails its profile.
pub struct SurfaceQuality {
    pub profile: Profile,
    /// The lump size it looks for, in world units (0: the kernel's default,
    /// 4% of the mesh's size), or as a share of the mesh's size.
    pub scale: f64,
    pub scale_share: f64,
    /// Relief finer than this share of the mesh's size (skin grain, scan or
    /// sculpt noise, texture) is smoothed away first, so only the band from
    /// here up to `scale` is judged. 0 keeps everything.
    pub ignore_below_share: f64,
    pub laplacian: bool,
    pub skip_masked: bool,
}

impl SurfaceQuality {
    fn from_params(params: &Value) -> Result<Self, String> {
        let mut profile = Profile::named(text(params, "profile", "organic")?)?;
        profile.rough_degrees = num(params, "rough_degrees", profile.rough_degrees)?;
        profile.p95_degrees = num(params, "p95_degrees", profile.p95_degrees)?;
        for (key, slot) in [
            ("max_ridges", &mut profile.max_ridges),
            ("max_crescents", &mut profile.max_crescents),
            ("max_bumps", &mut profile.max_bumps),
        ] {
            if let Some(n) = params.get(key).and_then(Value::as_u64) {
                *slot = usize::try_from(n).unwrap_or(usize::MAX);
            }
        }
        if let Some(b) = params.get("lines_allowed").and_then(Value::as_bool) {
            profile.lines_allowed = b;
        }
        Ok(Self {
            profile,
            scale: num(params, "scale", 0.0)?,
            scale_share: num(params, "scale_share", 0.0)?,
            ignore_below_share: num(params, "ignore_below_share", 0.0)?,
            laplacian: match text(params, "filter", "taubin")? {
                "taubin" => false,
                "laplacian" => true,
                other => return Err(format!("filter is taubin or laplacian, not {other}")),
            },
            skip_masked: params.get("skip_masked").and_then(Value::as_bool) == Some(true),
        })
    }
}

impl Evaluator for SurfaceQuality {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let only = region.vertices(mesh)?;
        let size = super::mutate::size(mesh);
        let mut band = String::new();
        let filtered;
        let measured = if self.ignore_below_share > 0.0 {
            let mut copy = mesh.clone();
            copy.selection.mode = crate::select::Mode::Vertex;
            copy.apply_selection(
                crate::select::SetOp::Set,
                only.clone(),
                std::collections::BTreeSet::new(),
                std::collections::BTreeSet::new(),
            );
            match copy.smooth_selection_to_scale(
                self.ignore_below_share * size,
                crate::clothing_ops::SmoothMode::Taubin,
            ) {
                Ok(_) => {
                    band = format!(
                        ", relief under {:.4} ignored",
                        self.ignore_below_share * size
                    );
                }
                // Finer than two edges: the mesh can't hold relief that fine.
                Err(why) if why.contains("under two edges") => {}
                Err(why) => return Err(Cannot::Failed(why)),
            }
            filtered = copy;
            &filtered
        } else {
            mesh
        };
        let scope = Scope {
            only: Some(only),
            skip_masked: self.skip_masked,
            scale: if self.scale_share > 0.0 {
                self.scale_share * size
            } else {
                self.scale
            },
            laplacian: self.laplacian,
            ..Scope::default()
        };
        let r = measured.surface_quality(&self.profile, &scope);
        Ok(Verdict {
            flagged: !r.pass,
            readings: vec![
                ("p95_degrees".into(), r.p95_degrees),
                ("mean_degrees".into(), r.mean_degrees),
                ("faults".into(), crate::reference::count(r.faults.len())),
            ],
            note: format!(
                "{} profile: p95 {:.2}°, {} faults{band}",
                self.profile.name,
                r.p95_degrees,
                r.faults.len()
            ),
        })
    }
}

/// `reference_score`: flagged when the outline's `IoU` is under `min_iou`.
pub struct Silhouette {
    pub reference: String,
    pub min_iou: f64,
    pub window: Window,
}

impl Evaluator for Silhouette {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let part = region.whole_or_part()?;
        has_reference(mesh, &self.reference)?;
        let s = mesh
            .reference_score(&self.reference, part, &self.window)
            .map_err(drawn)?;
        Ok(Verdict {
            flagged: s.iou < self.min_iou,
            readings: vec![("iou".into(), s.iou)],
            note: format!(
                "IoU {:.3} against {} (min {})",
                s.iou, self.reference, self.min_iou
            ),
        })
    }
}

/// `reference_detail`: flagged when the creases don't line up
/// (`gradient_ncc` low) or the mesh is much smoother or busier than the
/// reference (`detail_ratio` out of range).
pub struct Detail {
    pub reference: String,
    pub min_gradient_ncc: f64,
    pub min_detail_ratio: f64,
    pub max_detail_ratio: f64,
    pub window: Window,
}

impl Evaluator for Detail {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let part = region.whole_or_part()?;
        has_reference(mesh, &self.reference)?;
        let s = mesh
            .reference_detail(&self.reference, part, &self.window)
            .map_err(drawn)?;
        let flagged = s.gradient_ncc < self.min_gradient_ncc
            || !(self.min_detail_ratio..=self.max_detail_ratio).contains(&s.detail_ratio);
        Ok(Verdict {
            flagged,
            readings: vec![
                ("luma_ncc".into(), s.luma_ncc),
                ("gradient_ncc".into(), s.gradient_ncc),
                ("detail_ratio".into(), s.detail_ratio),
            ],
            note: format!(
                "gradient_ncc {:.3}, detail_ratio {:.2} against {}",
                s.gradient_ncc, s.detail_ratio, self.reference
            ),
        })
    }
}
