//! Small openings through a flat piece. Positions stay in the rest frame.
use super::{Obstacles, PoisonError};
use genos_math::Vec3;

#[derive(Default, Debug)]
pub(super) struct Sheet {
    pending: Vec<(Vec3, f32)>,
    slots: Vec<(Vec3, Vec3, Vec3, f32)>,
}

fn nearest(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let v = b - a;
    a + v * ((p - a).dot(v) / v.length_squared().max(1e-12)).clamp(0., 1.)
}

impl Sheet {
    fn strike(&mut self, point: Vec3, n: Vec3, radius: f32, weight: f32) -> bool {
        let flat = |v: Vec3| v - n * (v - point).dot(n);
        let link = radius * 2.;
        let mut closest = None;
        let mut distance = link;
        for &(a, b, _, _) in &self.slots {
            let q = nearest(point, flat(a), flat(b));
            let d = (point - q).length();
            if d < distance {
                distance = d;
                closest = Some(q);
            }
        }
        if let Some(q) = closest {
            if distance < radius * 0.95 {
                return false;
            }
            self.slots.push((q, point, n, radius));
            return true;
        }
        let new_hit = self.pending.len();
        self.pending.push((point, weight));
        let mut cluster = vec![point];
        let mut total = weight;
        // Expand the connected component even if the bridging hit arrived first.
        let mut joined = vec![false; self.pending.len()];
        joined[new_hit] = true;
        let mut cursor = 0;
        while total < 1. {
            let Some(&q) = cluster.get(cursor) else {
                return false;
            };
            for (i, &(p, w)) in self.pending.iter().enumerate() {
                if !joined[i] && (flat(p) - q).length() <= link {
                    joined[i] = true;
                    total += w;
                    cluster.push(flat(p));
                    if total >= 1. {
                        break;
                    }
                }
            }
            cursor += 1;
        }
        self.pending.retain(|&(p, _)| !cluster.contains(&flat(p)));
        // Connect each hit to its nearest earlier neighbour. A tight group
        // overlaps into a single opening, while a bent line follows its path.
        if cluster.len() == 1 {
            self.slots.push((point, point, n, radius));
        }
        for i in 1..cluster.len() {
            let p = cluster[i];
            let q = *cluster[..i]
                .iter()
                .min_by(|&&a, &&b| {
                    (p - a)
                        .length_squared()
                        .total_cmp(&(p - b).length_squared())
                })
                .unwrap_or(&point);
            if i == 1 || p != q {
                self.slots.push((q, p, n, radius));
            }
        }
        true
    }
}

impl Obstacles {
    /// Accumulate local damage on a planar sheet. One unit opens the cluster.
    pub fn score_sheet(&self, face: usize, point: Vec3, normal: Vec3, radius: f32, weight: f32) {
        let Some(piece) = self.piece(face) else {
            return;
        };
        if !(radius > 0.
            && weight > 0.
            && radius.is_finite()
            && weight.is_finite()
            && point.length_squared().is_finite()
            && (0.99..1.01).contains(&normal.length_squared()))
        {
            return;
        }
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        let sheet = state
            .cuts
            .entry((piece.structure.clone(), piece.piece.clone()))
            .or_default();
        if sheet.strike(point, normal, radius, weight) {
            state.revision += 1;
        }
    }

    /// Rest-space slot endpoints, sheet normal and radius, grouped by piece.
    #[must_use]
    pub fn sheet_slots(&self, structure: &str, panel: &str) -> Vec<(Vec3, Vec3, Vec3, f32)> {
        let state = self.read_damage();
        if state.cuts.is_empty() {
            return vec![];
        }
        state
            .cuts
            .get(&(structure.to_owned(), panel.to_owned()))
            .map_or_default(|s| s.slots.clone())
    }

    /// Both faces of a short through trace must clear the opening.
    #[must_use]
    pub fn clears_sheet(&self, face: usize, entry: Vec3, exit: Vec3) -> bool {
        let Some(piece) = self.piece(face) else {
            return false;
        };
        let state = self.read_damage();
        if state.cuts.is_empty() {
            return false;
        }
        let Some(sheet) = state
            .cuts
            .get(&(piece.structure.clone(), piece.piece.clone()))
        else {
            return false;
        };
        [entry, (entry + exit) * 0.5, exit].into_iter().all(|p| {
            sheet.slots.iter().any(|&(a, b, n, r)| {
                let flat = p - n * (p - a).dot(n);
                (flat - nearest(flat, a, b)).length_squared() < r * r
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_connects_in_any_order() {
        for order in [[0., -1., 1.], [-1., 0., 1.], [1., -1., 0.]] {
            let mut sheet = Sheet::default();
            for (i, x) in order.into_iter().enumerate() {
                assert_eq!(
                    sheet.strike(Vec3::X * x * 0.011, Vec3::Z, 0.007, 1. / 3.),
                    i == 2
                );
            }
            assert_eq!(sheet.slots.len(), 2);
            assert!(sheet.pending.is_empty());
        }
    }
}
