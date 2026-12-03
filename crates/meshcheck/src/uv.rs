//! UV stretch, texel density, mirroring and range.
//!
//! Stretch is the ratio of the larger to the smaller singular value of the
//! map from texture space to the surface (Sander et al., "Texture Mapping
//! Progressive Meshes", SIGGRAPH 2001): 1 is a map that keeps shape, 2 is a
//! texture drawn twice as long one way as the other. Texel density is the
//! texture size divided by the surface length one UV unit covers (the
//! geometric mean of the two singular values).

use crate::model::{count, cross, dot, length, sub, Model};

/// One face's measure.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceStretch {
    pub face: u64,
    pub stretch: f64,
}

/// Texel density in pixels per mesh unit, over the mapped faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Density {
    pub min: f64,
    pub median: f64,
    pub max: f64,
    /// `max / min`.
    pub ratio: f64,
}

/// What the UV check found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uv {
    /// The mesh has no UVs at all (a blockout), which is not a failure.
    pub unmapped: bool,
    pub mapped_faces: usize,
    /// Faces with a corner that has no UV, or with no UV at all.
    pub incomplete_faces: Vec<u64>,
    /// Faces whose UVs have no area.
    pub degenerate_faces: Vec<u64>,
    /// Faces wound opposite to most of the mapped faces in UV space.
    pub mirrored_faces: usize,
    pub out_of_range_faces: usize,
    pub stretch_mean: f64,
    pub stretch_p95: f64,
    /// The worst faces, worst first.
    pub worst: Vec<FaceStretch>,
    pub density: Option<Density>,
}

const WORST: usize = 5;

/// `texture_size` is the side of the square texture in pixels, for density.
#[must_use]
pub fn check(model: &Model, texture_size: Option<f64>) -> Uv {
    let mut out = Uv {
        unmapped: model.uvs.is_empty(),
        ..Uv::default()
    };
    let mut stretches: Vec<FaceStretch> = Vec::new();
    let mut densities: Vec<f64> = Vec::new();
    let (mut positive, mut negative) = (0_usize, 0_usize);
    for (&id, corners) in &model.faces {
        let uvs: Option<Vec<[f64; 2]>> = model
            .uvs
            .get(&id)
            .and_then(|map| corners.iter().map(|v| map.get(v).copied()).collect());
        let (Some(uvs), Some(points)) = (uvs, model.corners(corners)) else {
            out.incomplete_faces.push(id);
            continue;
        };
        if corners.len() < 3 {
            continue;
        }
        if uvs
            .iter()
            .any(|uv| uv.iter().any(|c| !(0.0..=1.0).contains(c)))
        {
            out.out_of_range_faces += 1;
        }
        let mut worst_stretch = 1.0_f64;
        let (mut area_uv, mut density_sum, mut triangles) = (0.0, 0.0, 0_usize);
        for i in 1..corners.len() - 1 {
            let tri = [
                (points[0], uvs[0]),
                (points[i], uvs[i]),
                (points[i + 1], uvs[i + 1]),
            ];
            let Some((stretch, size, signed)) = triangle(tri) else {
                continue;
            };
            worst_stretch = worst_stretch.max(stretch);
            area_uv += signed;
            density_sum += size;
            triangles += 1;
        }
        if triangles == 0 {
            out.degenerate_faces.push(id);
            continue;
        }
        out.mapped_faces += 1;
        if area_uv > 0.0 {
            positive += 1;
        } else {
            negative += 1;
        }
        stretches.push(FaceStretch {
            face: id,
            stretch: worst_stretch,
        });
        if let Some(side) = texture_size {
            densities.push(side / (density_sum / count(triangles)));
        }
    }
    out.mirrored_faces = positive.min(negative);
    if !stretches.is_empty() {
        out.stretch_mean =
            stretches.iter().map(|f| f.stretch).sum::<f64>() / count(stretches.len());
        stretches.sort_by(|a, b| b.stretch.total_cmp(&a.stretch));
        out.stretch_p95 = percentile_of_sorted_desc(&stretches);
        out.worst = stretches.into_iter().take(WORST).collect();
    }
    densities.sort_by(f64::total_cmp);
    if let (Some(&min), Some(&max)) = (densities.first(), densities.last()) {
        let median = densities[densities.len() / 2];
        out.density = Some(Density {
            min,
            median,
            max,
            ratio: if min > 0.0 { max / min } else { f64::INFINITY },
        });
    }
    out
}

/// The 95th percentile of values sorted largest first: the value 5% from the top.
fn percentile_of_sorted_desc(sorted: &[FaceStretch]) -> f64 {
    let at = (sorted.len() - 1) / 20;
    sorted.get(at).map_or(0.0, |f| f.stretch)
}

/// Stretch, surface length per UV unit, and signed UV area for one triangle.
/// `None` when the UV triangle has no area or the surface triangle has none.
fn triangle(tri: [([f64; 3], [f64; 2]); 3]) -> Option<(f64, f64, f64)> {
    let [(p0, q0), (p1, q1), (p2, q2)] = tri;
    let area = ((q1[0] - q0[0]) * (q2[1] - q0[1]) - (q2[0] - q0[0]) * (q1[1] - q0[1])) * 0.5;
    if area.abs() < 1e-14 || length(cross(sub(p1, p0), sub(p2, p0))) < 1e-14 {
        return None;
    }
    let scale = |a: [f64; 3], b: [f64; 3], c: [f64; 3], wa: f64, wb: f64, wc: f64| {
        [0, 1, 2].map(|k| (a[k] * wa + b[k] * wb + c[k] * wc) / (2.0 * area))
    };
    let ss = scale(p0, p1, p2, q1[1] - q2[1], q2[1] - q0[1], q0[1] - q1[1]);
    let st = scale(p0, p1, p2, q2[0] - q1[0], q0[0] - q2[0], q1[0] - q0[0]);
    let (a, b, c) = (dot(ss, ss), dot(ss, st), dot(st, st));
    let root = ((a - c).powi(2) + 4.0 * b * b).sqrt();
    let big = (0.5 * (a + c + root)).max(0.0).sqrt();
    let small = (0.5 * (a + c - root)).max(0.0).sqrt();
    if small < 1e-12 {
        return Some((f64::INFINITY, (big * small).sqrt(), area));
    }
    Some((big / small, (big * small).sqrt(), area))
}

impl Uv {
    /// Compact failures against a stretch limit and a density ratio limit.
    #[must_use]
    pub fn failures(&self, stretch_limit: f64, density_ratio_limit: f64) -> Vec<String> {
        let mut out = Vec::new();
        if !self.unmapped && !self.incomplete_faces.is_empty() {
            out.push(format!(
                "{} faces without complete UVs",
                self.incomplete_faces.len()
            ));
        }
        if !self.degenerate_faces.is_empty() {
            out.push(format!(
                "{} faces with zero UV area",
                self.degenerate_faces.len()
            ));
        }
        if self.stretch_p95 > stretch_limit {
            out.push(format!(
                "UV stretch p95 {:.2} over {stretch_limit:.2}",
                self.stretch_p95
            ));
        }
        if let Some(density) = &self.density {
            if density.ratio > density_ratio_limit {
                out.push(format!(
                    "texel density ratio {:.1} over {density_ratio_limit:.1}",
                    density.ratio
                ));
            }
        }
        out
    }
}
