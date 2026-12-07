//! One score for a document: rig fit, deformation, silhouette, detail,
//! clothing poke-through, and texture and face.

use std::collections::BTreeMap;

use genos_json::{array, bool as json_bool, float, object, string, Value};

use crate::model::{count, length, sub, Model};
use crate::{fit, json, Options, Report};

/// Front-view occupancy of a reference silhouette, row-major, 0 or 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<u8>,
}

/// Clothing as an inner part (the body) and an outer part (a garment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClothingPair {
    pub inner: Vec<u64>,
    pub outer: Vec<u64>,
    pub inner_name: String,
    pub outer_name: String,
}

/// How detailed the surface is: median edge length over the bounding diagonal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub median_edge: f64,
    pub bound: f64,
    /// `median_edge / bound`, 0 when the mesh has no extent.
    pub ratio: f64,
    pub limit: f64,
}

impl Detail {
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        if self.bound > 1e-12 && self.ratio > self.limit + 1e-12 {
            vec![format!(
                "median edge is {:.3} of the bounds (limit {:.3}): the surface is still crude",
                self.ratio, self.limit
            )]
        } else {
            Vec::new()
        }
    }
}

/// Jaccard overlap of the projected front silhouette against a reference mask.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Silhouette {
    pub iou: f64,
    pub limit: f64,
    pub width: usize,
    pub height: usize,
}

impl Silhouette {
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        if self.iou + 1e-12 < self.limit {
            vec![format!(
                "front silhouette overlaps the reference by {:.0}% (limit {:.0}%)",
                self.iou * 100.0,
                self.limit * 100.0
            )]
        } else {
            Vec::new()
        }
    }
}

/// Vertices of an inner part that sit outside the outer part's volume.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clothing {
    pub inner: String,
    pub outer: String,
    pub poking: Vec<u64>,
}

impl Clothing {
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        if self.poking.is_empty() {
            Vec::new()
        } else {
            vec![format!(
                "{} pokes through {}: {} vertices",
                self.inner,
                self.outer,
                self.poking.len()
            )]
        }
    }
}

/// Whether a named face or head region has mapped UVs. Front-shot
/// readability is not scored here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub vertices: usize,
    pub mapped_faces: usize,
    pub present: bool,
}

impl Face {
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        if !self.present {
            vec!["no face or head region to score".into()]
        } else if self.mapped_faces == 0 {
            vec!["the face or head has no UVs".into()]
        } else {
            Vec::new()
        }
    }
}

/// The combined evaluation of one document.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluation {
    pub report: Report,
    pub fit: fit::Fit,
    pub detail: Detail,
    pub silhouette: Option<Silhouette>,
    pub clothing: Option<Clothing>,
    pub face: Face,
    pub failures: Vec<String>,
}

/// Run every score in [`Options`].
#[must_use]
pub fn evaluate(model: &Model, options: &Options) -> Evaluation {
    let report = crate::run(model, options);
    let fit = fit::check(
        model,
        options.fit_outside_fraction,
        options.fit_outside_distance,
        options.fit_centroid_ratio,
    );
    let detail = detail(model, options.detail_edge_ratio);
    let silhouette = options
        .silhouette
        .as_ref()
        .map(|mask| silhouette(model, mask, options.silhouette_iou_limit));
    let clothing = options.clothing.as_ref().map(|pair| clothing(model, pair));
    let face = face(model, options.face_vertices.as_deref());
    let mut failures = report.failures.clone();
    let mut gather = |check: &str, list: Vec<String>| {
        failures.extend(list.into_iter().map(|f| format!("{check}: {f}")));
    };
    gather("fit", fit.failures());
    gather("detail", detail.failures());
    if let Some(s) = &silhouette {
        gather("silhouette", s.failures());
    }
    if let Some(c) = &clothing {
        gather("clothing", c.failures());
    }
    if options.face_vertices.is_some() {
        gather("face", face.failures());
    }
    Evaluation {
        report,
        fit,
        detail,
        silhouette,
        clothing,
        face,
        failures,
    }
}

impl Evaluation {
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![
            ("ok", json_bool(self.failures.is_empty())),
            (
                "failures",
                array(self.failures.iter().map(|f| string(f.clone())).collect()),
            ),
            ("topology", json::topology(&self.report.topology)),
            ("uv", json::uv(&self.report.uv)),
            ("skin", json::skin(&self.report.skin)),
            ("pose", json::pose(&self.report.pose)),
            ("joint_loops", json::joint_loops(&self.report.pose.joint_loops)),
            ("budget", json::budget(&self.report.budget)),
            ("fit", fit_json(&self.fit)),
            (
                "detail",
                object([
                    ("median_edge", float(self.detail.median_edge)),
                    ("bound", float(self.detail.bound)),
                    ("ratio", float(self.detail.ratio)),
                    ("limit", float(self.detail.limit)),
                ]),
            ),
            (
                "face",
                object([
                    ("present", json_bool(self.face.present)),
                    ("vertices", json::num(self.face.vertices)),
                    ("mapped_faces", json::num(self.face.mapped_faces)),
                ]),
            ),
        ];
        if let Some(s) = &self.silhouette {
            pairs.push((
                "silhouette",
                object([
                    ("iou", float(s.iou)),
                    ("limit", float(s.limit)),
                    ("width", json::num(s.width)),
                    ("height", json::num(s.height)),
                ]),
            ));
        }
        if let Some(c) = &self.clothing {
            pairs.push((
                "clothing",
                object([
                    ("inner", string(c.inner.clone())),
                    ("outer", string(c.outer.clone())),
                    ("poking", json::ids(&c.poking)),
                ]),
            ));
        }
        // object() wants a fixed array; build via Value::Object.
        Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    #[must_use]
    pub fn summary(&self) -> String {
        let mut lines = vec![self.report.summary()];
        let f = &self.fit;
        let outside = f
            .bones
            .iter()
            .map(|b| b.outside_fraction)
            .fold(0.0, f64::max);
        lines.push(format!(
            "fit: {} bones, worst {:.0}% outside, {} closed",
            f.bones.len(),
            outside * 100.0,
            if f.closed { "mesh is" } else { "mesh is not" }
        ));
        lines.push(format!(
            "detail: median edge {:.3} of the bounds (limit {:.3})",
            self.detail.ratio, self.detail.limit
        ));
        if let Some(s) = &self.silhouette {
            lines.push(format!(
                "silhouette: {:.0}% overlap with the reference (limit {:.0}%)",
                s.iou * 100.0,
                s.limit * 100.0
            ));
        }
        if let Some(c) = &self.clothing {
            lines.push(format!(
                "clothing: {} through {}, {} poking vertices",
                c.inner,
                c.outer,
                c.poking.len()
            ));
        }
        if self.face.present {
            lines.push(format!(
                "face: {} vertices, {} mapped faces (front-shot readability is not scored)",
                self.face.vertices, self.face.mapped_faces
            ));
        }
        let report_text = self.report.summary();
        for f in &self.failures {
            let line = format!("FAIL {f}");
            if !report_text.contains(&line) {
                lines.push(line);
            }
        }
        lines.join("\n")
    }
}

fn fit_json(f: &fit::Fit) -> Value {
    object([
        ("closed", json_bool(f.closed)),
        ("outside_fraction_limit", float(f.outside_fraction_limit)),
        ("outside_distance_limit", float(f.outside_distance_limit)),
        ("centroid_ratio_limit", float(f.centroid_ratio_limit)),
        (
            "bones",
            array(
                f.bones
                    .iter()
                    .map(|b| {
                        object([
                            ("name", string(b.name.clone())),
                            ("outside_fraction", float(b.outside_fraction)),
                            ("max_outside", float(b.max_outside)),
                            (
                                "centroid_offset",
                                b.centroid_offset.map_or(Value::Null, float),
                            ),
                            (
                                "section_radius",
                                b.section_radius.map_or(Value::Null, float),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn detail(model: &Model, limit: f64) -> Detail {
    let mut edges = Vec::new();
    for corners in model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            if a >= b {
                continue;
            }
            if let (Some(&pa), Some(&pb)) = (model.vertices.get(&a), model.vertices.get(&b)) {
                edges.push(length(sub(pa, pb)));
            }
        }
    }
    edges.sort_by(f64::total_cmp);
    let median = if edges.is_empty() {
        0.0
    } else {
        edges[edges.len() / 2]
    };
    let bound = bounding_diagonal(model);
    Detail {
        median_edge: median,
        bound,
        ratio: if bound > 1e-12 { median / bound } else { 0.0 },
        limit,
    }
}

fn bounding_diagonal(model: &Model) -> f64 {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in model.vertices.values() {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if min[0] > max[0] {
        0.0
    } else {
        length(sub(max, min))
    }
}

fn silhouette(model: &Model, mask: &Mask, limit: f64) -> Silhouette {
    let width = mask.width.max(1);
    let height = mask.height.max(1);
    let projected = project(model, width, height);
    let mut inter = 0usize;
    let mut union = 0usize;
    let cells = width.saturating_mul(height);
    for i in 0..cells {
        let occupied = *projected.get(i).unwrap_or(&0) > 0;
        let referenced = *mask.cells.get(i).unwrap_or(&0) > 0;
        if occupied && referenced {
            inter += 1;
        }
        if occupied || referenced {
            union += 1;
        }
    }
    Silhouette {
        iou: if union == 0 {
            1.0
        } else {
            count(inter) / count(union)
        },
        limit,
        width,
        height,
    }
}

/// Front view, Y up, looking along −Z, fitted to the mesh bounds with a small pad.
#[must_use]
pub fn project(model: &Model, width: usize, height: usize) -> Vec<u8> {
    let mut cells = vec![0u8; width.saturating_mul(height)];
    if width == 0 || height == 0 || model.vertices.is_empty() {
        return cells;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in model.vertices.values() {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let pad_x = (max[0] - min[0]).max(1e-9) * 0.05;
    let pad_y = (max[1] - min[1]).max(1e-9) * 0.05;
    min[0] -= pad_x;
    max[0] += pad_x;
    min[1] -= pad_y;
    max[1] += pad_y;
    let sx = count(width) / (max[0] - min[0]).max(1e-9);
    let sy = count(height) / (max[1] - min[1]).max(1e-9);
    let to = |p: [f64; 3]| {
        let x = (p[0] - min[0]) * sx;
        let y = (max[1] - p[1]) * sy; // y up, row 0 at the top
        (x, y)
    };
    for corners in model.faces.values() {
        let pts: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|c| model.vertices.get(c).copied())
            .collect();
        for k in 1..pts.len().saturating_sub(1) {
            fill_triangle(
                &mut cells,
                width,
                height,
                [to(pts[0]), to(pts[k]), to(pts[k + 1])],
            );
        }
    }
    cells
}

fn pixel(value: f64, cap: usize) -> usize {
    if !value.is_finite() || value <= 0.0 || cap == 0 {
        return 0;
    }
    let last = cap.saturating_sub(1);
    if value >= count(cap) {
        last
    } else {
        // value is in 0..cap; floor is a pixel index.
        index_from_floor(value, cap)
    }
}

/// The largest index whose left edge is at or below `value`, in 0..cap.
fn index_from_floor(value: f64, cap: usize) -> usize {
    (1..cap).take_while(|&i| count(i) <= value).count()
}

fn mid_pixel(index: usize) -> f64 {
    count(index) + 0.5
}

fn fill_triangle(cells: &mut [u8], width: usize, height: usize, pts: [(f64, f64); 3]) {
    let xs = pts.map(|p| p.0);
    let ys = pts.map(|p| p.1);
    let col_min = pixel(
        xs.iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0),
        width,
    );
    let col_max = pixel(
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil(),
        width,
    );
    let row_min = pixel(
        ys.iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0),
        height,
    );
    let row_max = pixel(
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil(),
        height,
    );
    for row in row_min..=row_max {
        for col in col_min..=col_max {
            if barycentric(pts, mid_pixel(col), mid_pixel(row)) {
                cells[row * width + col] = 1;
            }
        }
    }
}

fn barycentric(pts: [(f64, f64); 3], px: f64, py: f64) -> bool {
    let [(x0, y0), (x1, y1), (x2, y2)] = pts;
    let den = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2);
    if den.abs() < 1e-18 {
        return false;
    }
    let a = ((y1 - y2) * (px - x2) + (x2 - x1) * (py - y2)) / den;
    let b = ((y2 - y0) * (px - x2) + (x0 - x2) * (py - y2)) / den;
    let c = 1.0 - a - b;
    a >= -1e-9 && b >= -1e-9 && c >= -1e-9
}

fn clothing(model: &Model, pair: &ClothingPair) -> Clothing {
    let outer_verts: BTreeMap<u64, [f64; 3]> = pair
        .outer
        .iter()
        .filter_map(|id| model.vertices.get(id).map(|&p| (*id, p)))
        .collect();
    let outer_faces: BTreeMap<u64, Vec<u64>> = model
        .faces
        .iter()
        .filter(|(_, corners)| corners.iter().all(|c| outer_verts.contains_key(c)))
        .map(|(id, c)| (*id, c.clone()))
        .collect();
    let shell = Model {
        vertices: outer_verts,
        faces: outer_faces,
        ..Model::default()
    };
    let mut poking = Vec::new();
    for &id in &pair.inner {
        let Some(&p) = model.vertices.get(&id) else {
            continue;
        };
        if fit::contains(&shell, p) == Some(false) {
            poking.push(id);
        }
    }
    Clothing {
        inner: pair.inner_name.clone(),
        outer: pair.outer_name.clone(),
        poking,
    }
}

fn face(model: &Model, vertices: Option<&[u64]>) -> Face {
    let Some(list) = vertices else {
        return Face::default();
    };
    if list.is_empty() {
        return Face {
            present: false,
            ..Face::default()
        };
    }
    let set: std::collections::BTreeSet<u64> = list.iter().copied().collect();
    let mapped = model
        .faces
        .iter()
        .filter(|(id, corners)| {
            corners.iter().any(|c| set.contains(c))
                && model
                    .uvs
                    .get(id)
                    .is_some_and(|uv| corners.iter().all(|c| uv.contains_key(c)))
        })
        .count();
    Face {
        vertices: list
            .iter()
            .filter(|id| model.vertices.contains_key(id))
            .count(),
        mapped_faces: mapped,
        present: true,
    }
}

// Silence unused imports if rustc flags uv/budget/skin at this module level — they are used via report.
