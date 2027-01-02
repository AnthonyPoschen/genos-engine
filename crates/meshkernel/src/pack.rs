//! Packing: place the islands of a UV map in the unit square without
//! overlap. Unweighted islands share one scale; named parts in `weights` scale
//! their islands linearly before packing so high-detail regions (such as head
//! and hands) receive higher texel density.
//!
//! Islands are placed as their bounding boxes on shelves, tallest first,
//! with a gap around each. The scale is the largest that fits, found by
//! halving. Rotation and fitting one island inside another's hole are not
//! done, so a map of long thin islands wastes room; the report says how much.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{cross, length, sub};
use crate::Mesh;

/// What a pack did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pack {
    pub islands: usize,
    /// The base factor every unweighted island was scaled by.
    pub scale: f64,
    /// Island area as a share of the unit square.
    pub used: f64,
    /// Median texel density (pixels per meter at `texture_size`) for each part.
    pub texel_density: BTreeMap<String, f64>,
}

struct Box2 {
    low: [f64; 2],
    size: [f64; 2],
}

/// Shelf positions for boxes of these sizes, each with `gap` all round, in
/// the unit square, or `None` when they do not fit. Positions are of the box
/// itself, not of its gap.
fn shelves(sizes: &[[f64; 2]], gap: f64) -> Option<Vec<[f64; 2]>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[b][1].total_cmp(&sizes[a][1]).then(a.cmp(&b)));
    let mut at = vec![[0.0; 2]; sizes.len()];
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0_f64);
    for i in order {
        let (w, h) = (sizes[i][0] + 2.0 * gap, sizes[i][1] + 2.0 * gap);
        if w > 1.0 {
            return None;
        }
        if x + w > 1.0 {
            y += row;
            x = 0.0;
            row = 0.0;
        }
        at[i] = [x + gap, y + gap];
        x += w;
        row = row.max(h);
        if y + row > 1.0 {
            return None;
        }
    }
    Some(at)
}

impl Mesh {
    /// Scale and move the islands of every face that has UVs into the unit
    /// square, `gap` (a share of the square) clear all round each.
    ///
    /// # Errors
    /// No face has UVs, `gap` is not from 0 up to a quarter, or the islands do
    /// not fit with that gap.
    pub fn pack_uvs(&mut self, gap: f64) -> Result<Pack, String> {
        self.pack_uvs_weighted(gap, &BTreeMap::new(), 1024.0)
    }

    /// Scale and move every mapped island into the unit square with per-part
    /// linear scale multipliers in `weights` (default `1.0`). Islands whose
    /// faces belong to a weighted part (or any of its descendants) are scaled
    /// by that multiplier before shelf packing.
    ///
    /// # Errors
    /// No face has UVs, `gap` is not from 0 up to a quarter, `texture_size` is
    /// not positive, a weight is non-positive or non-finite, or the islands do
    /// not fit with that gap.
    pub fn pack_uvs_weighted(
        &mut self,
        gap: f64,
        weights: &BTreeMap<String, f64>,
        texture_size: f64,
    ) -> Result<Pack, String> {
        if !(0.0..0.25).contains(&gap) {
            return Err("the gap is from 0 up to a quarter of the square".into());
        }
        if !texture_size.is_finite() || texture_size <= 0.0 {
            return Err("texture_size must be a positive finite number".into());
        }
        for (part, &weight) in weights {
            if !weight.is_finite() || weight <= 0.0 {
                return Err(format!("weight for part {part} must be positive, got {weight}"));
            }
        }
        let mapped: Vec<u64> = self
            .model
            .faces
            .keys()
            .copied()
            .filter(|id| self.model.uvs.get(id).is_some_and(|uv| !uv.is_empty()))
            .collect();
        if mapped.is_empty() {
            return Err("no face has UVs; unwrap or project first".into());
        }
        let islands = self.islands(&mapped)?;
        let island_weights = self.island_weights(&islands, weights);
        let boxes: Vec<Box2> = islands
            .iter()
            .map(|island| {
                let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for uv in island
                    .iter()
                    .filter_map(|f| self.model.uvs.get(f))
                    .flat_map(BTreeMap::values)
                {
                    for k in 0..2 {
                        low[k] = low[k].min(uv[k]);
                        high[k] = high[k].max(uv[k]);
                    }
                }
                Box2 { low, size: [high[0] - low[0], high[1] - low[1]] }
            })
            .collect();
        let sizes_at = |scale: f64| -> Vec<[f64; 2]> {
            boxes
                .iter()
                .zip(&island_weights)
                .map(|(b, &w)| [b.size[0] * w * scale, b.size[1] * w * scale])
                .collect()
        };
        let widest = boxes
            .iter()
            .zip(&island_weights)
            .flat_map(|(b, &w)| [b.size[0] * w, b.size[1] * w])
            .fold(0.0_f64, f64::max);
        if widest <= 0.0 {
            return Err("every island has no size".into());
        }
        let (mut fits, mut over) = (0.0, 1.0 / widest);
        if shelves(&sizes_at(over), gap).is_some() {
            fits = over;
        } else {
            if shelves(&sizes_at(0.0), gap).is_none() {
                return Err(format!("{} islands do not fit with a gap of {gap}", boxes.len()));
            }
            for _ in 0..60 {
                let middle = f64::midpoint(fits, over);
                if shelves(&sizes_at(middle), gap).is_some() {
                    fits = middle;
                } else {
                    over = middle;
                }
            }
        }
        let scale = fits;
        let at = shelves(&sizes_at(scale), gap).ok_or("the islands do not fit")?;
        for (((island, b), &weight), place) in
            islands.iter().zip(&boxes).zip(&island_weights).zip(&at)
        {
            let effective = scale * weight;
            for face in island {
                if let Some(corners) = self.model.uvs.get_mut(face) {
                    for uv in corners.values_mut() {
                        *uv = [
                            (uv[0] - b.low[0]) * effective + place[0],
                            (uv[1] - b.low[1]) * effective + place[1],
                        ];
                    }
                }
            }
        }
        let used = boxes
            .iter()
            .zip(&island_weights)
            .map(|(b, &w)| (b.size[0] * w) * (b.size[1] * w))
            .sum::<f64>()
            * scale
            * scale;
        let texel_density = self.part_texel_density(texture_size);
        Ok(Pack { islands: boxes.len(), scale, used, texel_density })
    }

    /// Scale each UV island about its own corner so every island has the same
    /// UV area per square metre of surface: the island's UV area over its
    /// surface area is set to the median of all islands. An unwrap gives each
    /// island its own scale; after this a pack gives every part one texel
    /// density. Returns the largest change of scale (1 when all agreed).
    ///
    /// # Errors
    /// No face has UVs.
    pub fn equalize_uv_density(&mut self) -> Result<f64, String> {
        let mapped: Vec<u64> = self.model.faces.keys().copied().filter(|id| self.model.uvs.get(id).is_some_and(|uv| !uv.is_empty())).collect();
        if mapped.is_empty() {
            return Err("no face has UVs; unwrap or project first".into());
        }
        let islands = self.islands(&mapped)?;
        let ratios: Vec<Option<f64>> = islands
            .iter()
            .map(|island| {
                let (mut surface, mut uv) = (0.0, 0.0);
                for face in island {
                    let Some(corners) = self.model.faces.get(face) else { continue };
                    let Some(uvs) = self.model.uvs.get(face) else { continue };
                    let pts: Vec<[f64; 3]> = corners.iter().filter_map(|c| self.model.vertices.get(c).copied()).collect();
                    let tex: Vec<[f64; 2]> = corners.iter().filter_map(|c| uvs.get(c).copied()).collect();
                    if pts.len() != corners.len() || tex.len() != corners.len() {
                        continue;
                    }
                    for i in 1..pts.len().saturating_sub(1) {
                        let (edge_a, edge_b) = (crate::vec3::sub(pts[i], pts[0]), crate::vec3::sub(pts[i + 1], pts[0]));
                        let normal = crate::vec3::cross(edge_a, edge_b);
                        surface += 0.5 * (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
                        let (uv_a, uv_b) = ([tex[i][0] - tex[0][0], tex[i][1] - tex[0][1]], [tex[i + 1][0] - tex[0][0], tex[i + 1][1] - tex[0][1]]);
                        uv += 0.5 * (uv_a[0] * uv_b[1] - uv_a[1] * uv_b[0]).abs();
                    }
                }
                (surface > 0.0 && uv > 0.0).then_some(uv / surface)
            })
            .collect();
        let mut sorted: Vec<f64> = ratios.iter().flatten().copied().collect();
        if sorted.is_empty() {
            return Ok(1.0);
        }
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        let mut most: f64 = 1.0;
        for (island, ratio) in islands.iter().zip(&ratios) {
            let Some(ratio) = ratio else { continue };
            let k = (median / ratio).sqrt();
            most = most.max(k.max(1.0 / k));
            let low = island
                .iter()
                .filter_map(|f| self.model.uvs.get(f))
                .flat_map(BTreeMap::values)
                .fold([f64::INFINITY; 2], |m, uv| [m[0].min(uv[0]), m[1].min(uv[1])]);
            let high = island
                .iter()
                .filter_map(|f| self.model.uvs.get(f))
                .flat_map(BTreeMap::values)
                .fold([f64::NEG_INFINITY; 2], |m, uv| [m[0].max(uv[0]), m[1].max(uv[1])]);
            // Lay a tall island on its side: shelves of long, low islands
            // waste little of the square.
            let turn = high[1] - low[1] > high[0] - low[0];
            for face in island {
                if let Some(corners) = self.model.uvs.get_mut(face) {
                    for uv in corners.values_mut() {
                        let (du, dv) = ((uv[0] - low[0]) * k, (uv[1] - low[1]) * k);
                        *uv = if turn { [low[0] + dv, low[1] + (high[0] - low[0]) * k - du] } else { [low[0] + du, low[1] + dv] };
                    }
                }
            }
        }
        Ok(most)
    }

    /// Median texel density (pixels per meter at `texture_size`) for every
    /// part that has at least one mapped face with non-zero UV area.
    #[must_use]
    pub fn part_texel_density(&self, texture_size: f64) -> BTreeMap<String, f64> {
        if self.parts.is_empty() || !texture_size.is_finite() || texture_size <= 0.0 {
            return BTreeMap::new();
        }
        let mut face_density: BTreeMap<u64, f64> = BTreeMap::new();
        for (&face_id, corners) in &self.model.faces {
            if corners.len() < 3 {
                continue;
            }
            let Some(uv_map) = self.model.uvs.get(&face_id) else {
                continue;
            };
            let uvs: Option<Vec<[f64; 2]>> =
                corners.iter().map(|v| uv_map.get(v).copied()).collect();
            let points: Option<Vec<[f64; 3]>> =
                corners.iter().map(|v| self.model.vertices.get(v).copied()).collect();
            let (Some(uvs), Some(points)) = (uvs, points) else {
                continue;
            };
            let (mut size_sum, mut triangles) = (0.0_f64, 0_u32);
            for i in 1..corners.len() - 1 {
                let area_uv = ((uvs[i][0] - uvs[0][0]) * (uvs[i + 1][1] - uvs[0][1])
                    - (uvs[i + 1][0] - uvs[0][0]) * (uvs[i][1] - uvs[0][1]))
                    .abs()
                    * 0.5;
                let area_3d =
                    length(cross(sub(points[i], points[0]), sub(points[i + 1], points[0]))) * 0.5;
                if area_uv < 1e-14 || area_3d < 1e-14 {
                    continue;
                }
                size_sum += (area_3d / area_uv).sqrt();
                triangles += 1;
            }
            if triangles > 0 {
                let mean_size = size_sum / f64::from(triangles);
                if mean_size > 0.0 {
                    face_density.insert(face_id, texture_size / mean_size);
                }
            }
        }
        let mut out = BTreeMap::new();
        for name in self.parts.keys() {
            let Ok(verts) = self.part_vertices(name, true) else {
                continue;
            };
            let mut densities: Vec<f64> = self
                .model
                .faces
                .iter()
                .filter(|(_, corners)| corners.iter().all(|v| verts.contains(v)))
                .filter_map(|(id, _)| face_density.get(id).copied())
                .collect();
            if densities.is_empty() {
                continue;
            }
            densities.sort_by(f64::total_cmp);
            out.insert(name.clone(), densities[densities.len() / 2]);
        }
        out
    }

    fn island_weights(&self, islands: &[Vec<u64>], weights: &BTreeMap<String, f64>) -> Vec<f64> {
        if weights.is_empty() {
            return vec![1.0; islands.len()];
        }
        let depth = |name: &str| {
            let mut d = 0usize;
            let mut at = self.parts.get(name).and_then(|p| p.parent.as_deref());
            while let Some(parent) = at {
                d += 1;
                if d > self.parts.len() {
                    break;
                }
                at = self.parts.get(parent).and_then(|p| p.parent.as_deref());
            }
            d
        };
        let mut ranked: Vec<(usize, f64, BTreeSet<u64>)> = weights
            .iter()
            .filter_map(|(name, &weight)| {
                let verts = self.part_vertices(name, true).ok()?;
                Some((depth(name), weight, verts))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)));
        islands
            .iter()
            .map(|island| {
                let mut counts: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
                for face_id in island {
                    let Some(corners) = self.model.faces.get(face_id) else {
                        continue;
                    };
                    let w = ranked
                        .iter()
                        .find(|(_, _, verts)| corners.iter().all(|v| verts.contains(v)))
                        .map_or(1.0, |(_, weight, _)| *weight);
                    let entry = counts.entry(w.to_bits()).or_insert((0, w));
                    entry.0 += 1;
                }
                counts
                    .into_values()
                    .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
                    .map_or(1.0, |(_, w)| w)
            })
            .collect()
    }
}
