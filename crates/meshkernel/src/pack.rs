//! Packing: place the islands of a UV map in the unit square without
//! overlap, all at one scale so the texel density between them is kept.
//!
//! Islands are placed as their bounding boxes on shelves, tallest first,
//! with a gap around each. The scale is the largest that fits, found by
//! halving. Rotation and fitting one island inside another's hole are not
//! done, so a map of long thin islands wastes room; the report says how much.

use std::collections::BTreeMap;

use crate::Mesh;

/// What a pack did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pack {
    pub islands: usize,
    /// The factor every island was scaled by.
    pub scale: f64,
    /// Island area as a share of the unit square.
    pub used: f64,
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
        if !(0.0..0.25).contains(&gap) {
            return Err("the gap is from 0 up to a quarter of the square".into());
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
                Box2 {
                    low,
                    size: [high[0] - low[0], high[1] - low[1]],
                }
            })
            .collect();
        let sizes_at = |scale: f64| -> Vec<[f64; 2]> {
            boxes
                .iter()
                .map(|b| [b.size[0] * scale, b.size[1] * scale])
                .collect()
        };
        let widest = boxes.iter().flat_map(|b| b.size).fold(0.0_f64, f64::max);
        if widest <= 0.0 {
            return Err("every island has no size".into());
        }
        let (mut fits, mut over) = (0.0, 1.0 / widest);
        if shelves(&sizes_at(over), gap).is_some() {
            fits = over;
        } else {
            if shelves(&sizes_at(0.0), gap).is_none() {
                return Err(format!(
                    "{} islands do not fit with a gap of {gap}",
                    boxes.len()
                ));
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
        for ((island, b), place) in islands.iter().zip(&boxes).zip(&at) {
            for face in island {
                if let Some(corners) = self.model.uvs.get_mut(face) {
                    for uv in corners.values_mut() {
                        *uv = [
                            (uv[0] - b.low[0]) * scale + place[0],
                            (uv[1] - b.low[1]) * scale + place[1],
                        ];
                    }
                }
            }
        }
        let used = boxes.iter().map(|b| b.size[0] * b.size[1]).sum::<f64>() * scale * scale;
        Ok(Pack {
            islands: boxes.len(),
            scale,
            used,
        })
    }
}
