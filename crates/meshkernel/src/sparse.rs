//! A direct sparse solver: Cholesky in the order that nested dissection of
//! the mesh gives, so the fill stays small and the cost grows near
//! linearly where conjugate gradients grow with the island's width.
//!
//! The factorisation is the up-looking one in Davis, "Direct Methods for
//! Sparse Linear Systems" (SIAM 2006), chapter 4: one row of L at a time,
//! its shape read off the elimination tree. The order comes from cutting
//! the vertices in half along their longest direction, ordering each half,
//! and putting the vertices that touch both halves last (George, "Nested
//! Dissection of a Regular Finite Element Mesh", 1973, with geometry in
//! place of a graph partitioner).

/// A Cholesky factor of a symmetric positive definite matrix.
pub(crate) struct Factor {
    /// Column `j` of L: the diagonal first, then the rows below it.
    columns: Vec<Vec<(usize, f64)>>,
    /// `order[new]` is the old index.
    order: Vec<usize>,
    /// `place[old]` is the new index.
    place: Vec<usize>,
}

impl Factor {
    /// Factor the matrix of `size` rows whose entries are `entries`: `(row, column, value)` of
    /// one triangle of it, diagonal included, repeats added. `order[new]` is the old index.
    /// `None` when it is not positive definite.
    pub(crate) fn new(
        size: usize,
        entries: &[(usize, usize, f64)],
        order: Vec<usize>,
    ) -> Option<Self> {
        let mut place = vec![0; size];
        for (new, &old) in order.iter().enumerate() {
            place[old] = new;
        }
        // The upper triangle of the permuted matrix, by column.
        let mut upper: Vec<Vec<(usize, f64)>> = vec![Vec::new(); size];
        for &(row, column, value) in entries {
            let (a, b) = (place[row], place[column]);
            upper[a.max(b)].push((a.min(b), value));
        }
        for column in &mut upper {
            column.sort_by_key(|entry| entry.0);
            let mut merged: Vec<(usize, f64)> = Vec::with_capacity(column.len());
            for &(row, value) in column.iter() {
                match merged.last_mut() {
                    Some(last) if last.0 == row => last.1 += value,
                    _ => merged.push((row, value)),
                }
            }
            *column = merged;
        }
        // The elimination tree.
        let none = usize::MAX;
        let (mut parent, mut ancestor) = (vec![none; size], vec![none; size]);
        for (k, column) in upper.iter().enumerate() {
            for &(row, _) in column {
                let mut at = row;
                while at != none && at < k {
                    let next = ancestor[at];
                    ancestor[at] = k;
                    if next == none {
                        parent[at] = k;
                    }
                    at = next;
                }
            }
        }
        let mut columns: Vec<Vec<(usize, f64)>> = vec![Vec::new(); size];
        let (mut work, mut flag, mut stack) = (vec![0.0; size], vec![none; size], vec![0; size]);
        for k in 0..size {
            // The pattern of row k of L, in the order it must be solved.
            let mut top = size;
            flag[k] = k;
            let mut diagonal = 0.0;
            for &(row, value) in &upper[k] {
                if row == k {
                    diagonal += value;
                    continue;
                }
                work[row] += value;
                let (mut length, mut at) = (0, row);
                while flag[at] != k {
                    stack[length] = at;
                    length += 1;
                    flag[at] = k;
                    at = parent[at];
                }
                while length > 0 {
                    length -= 1;
                    top -= 1;
                    stack[top] = stack[length];
                }
            }
            for &row in &stack[top..size] {
                let factor = work[row] / columns[row][0].1;
                work[row] = 0.0;
                for &(below, value) in &columns[row][1..] {
                    work[below] -= value * factor;
                }
                diagonal -= factor * factor;
                columns[row].push((k, factor));
            }
            if diagonal <= 1e-300 || !diagonal.is_finite() {
                return None;
            }
            columns[k].insert(0, (k, diagonal.sqrt()));
        }
        Some(Self {
            columns,
            order,
            place,
        })
    }

    /// Solve for `target` (in the old numbering).
    pub(crate) fn solve(&self, target: &[f64]) -> Vec<f64> {
        let size = self.order.len();
        let mut work: Vec<f64> = self.order.iter().map(|&old| target[old]).collect();
        for column in 0..size {
            work[column] /= self.columns[column][0].1;
            let here = work[column];
            for &(row, value) in &self.columns[column][1..] {
                work[row] -= value * here;
            }
        }
        for column in (0..size).rev() {
            let mut sum = work[column];
            for &(row, value) in &self.columns[column][1..] {
                sum -= value * work[row];
            }
            work[column] = sum / self.columns[column][0].1;
        }
        self.place.iter().map(|&new| work[new]).collect()
    }
}

/// The vertices of a mesh in nested dissection order: `adjacent[v]` are the vertices next to `v`.
pub(crate) fn dissect(position: &[[f64; 3]], adjacent: &[Vec<usize>]) -> Vec<usize> {
    let mut out = Vec::with_capacity(position.len());
    let mut side = vec![0_u8; position.len()];
    split(
        (0..position.len()).collect(),
        position,
        adjacent,
        &mut side,
        &mut out,
    );
    out
}

fn split(
    mut group: Vec<usize>,
    position: &[[f64; 3]],
    adjacent: &[Vec<usize>],
    side: &mut [u8],
    out: &mut Vec<usize>,
) {
    if group.len() <= 48 {
        out.extend(group);
        return;
    }
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &v in &group {
        for axis in 0..3 {
            low[axis] = low[axis].min(position[v][axis]);
            high[axis] = high[axis].max(position[v][axis]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (high[a] - low[a]).total_cmp(&(high[b] - low[b])))
        .unwrap_or(0);
    group.sort_by(|&a, &b| {
        position[a][axis]
            .total_cmp(&position[b][axis])
            .then(a.cmp(&b))
    });
    let upper = group.split_off(group.len() / 2);
    for &v in &group {
        side[v] = 1;
    }
    for &v in &upper {
        side[v] = 2;
    }
    let (cut, lower): (Vec<usize>, Vec<usize>) = group
        .iter()
        .partition(|&&v| adjacent[v].iter().any(|&n| side[n] == 2));
    for &v in group.iter().chain(&upper) {
        side[v] = 0;
    }
    split(lower, position, adjacent, side, out);
    split(upper, position, adjacent, side, out);
    out.extend(cut);
}

#[cfg(test)]
mod tests {
    use super::{dissect, Factor};

    /// A grid's graph Laplacian plus the identity: positive definite, with the shape a mesh gives.
    type Grid = (Vec<(usize, usize, f64)>, Vec<[f64; 3]>, Vec<Vec<usize>>);

    fn grid(width: usize) -> Grid {
        let (mut entries, mut position, mut adjacent) =
            (Vec::new(), Vec::new(), vec![Vec::new(); width * width]);
        for y in 0..width {
            for x in 0..width {
                let at = y * width + x;
                position.push([
                    f64::from(u32::try_from(x).unwrap_or(0)),
                    f64::from(u32::try_from(y).unwrap_or(0)),
                    0.0,
                ]);
                entries.push((at, at, 5.0));
                if x + 1 < width {
                    entries.push((at, at + 1, -1.0));
                    adjacent[at].push(at + 1);
                    adjacent[at + 1].push(at);
                }
                if y + 1 < width {
                    entries.push((at, at + width, -1.0));
                    adjacent[at].push(at + width);
                    adjacent[at + width].push(at);
                }
            }
        }
        (entries, position, adjacent)
    }

    #[test]
    fn dissection_is_a_permutation() {
        let (_, position, adjacent) = grid(23);
        let mut order = dissect(&position, &adjacent);
        order.sort_unstable();
        assert_eq!(order, (0..23 * 23).collect::<Vec<_>>());
    }

    #[test]
    fn solving_returns_what_was_multiplied() {
        let size = 31;
        let (entries, position, adjacent) = grid(size);
        let count = size * size;
        let known: Vec<f64> = (0..count)
            .map(|at| f64::from(u32::try_from(at % 17).unwrap_or(0)) - 8.0)
            .collect();
        let mut target = vec![0.0; count];
        for &(row, column, value) in &entries {
            target[row] += value * known[column];
            if row != column {
                target[column] += value * known[row];
            }
        }
        let factor = Factor::new(count, &entries, dissect(&position, &adjacent));
        let solved = factor.map_or_default(|f| f.solve(&target));
        let worst = solved
            .iter()
            .zip(&known)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert_eq!(solved.len(), count);
        assert!(worst < 1e-9, "worst error {worst:e}");
    }

    #[test]
    fn a_matrix_that_is_not_positive_definite_is_refused() {
        let entries = [(0, 0, 1.0), (1, 1, 1.0), (0, 1, 2.0)];
        assert!(Factor::new(2, &entries, vec![0, 1]).is_none());
    }
}
