//! An inset and the regional mesh must use identical edge segments.
//! Merely interpolating more vertices on a long edge leaves T-junctions
//! that can reveal sky pixels after projection and rasterisation.

pub(super) fn triangles(
    row: usize,
    step: usize,
    // West, south, east, north. Internal edges keep every sample.
    stride: [usize; 4],
    mut emit: impl FnMut([usize; 3]),
) {
    let end = row - 1;
    let snap = |index: usize| {
        let (x, z) = (index % row, index / row);
        let round = |v, n| (v + n / 2) / n * n;
        let z = if x == 0 {
            round(z, stride[0])
        } else if x == end {
            round(z, stride[2])
        } else {
            z
        };
        let x = if z == 0 {
            round(x, stride[3])
        } else if z == end {
            round(x, stride[1])
        } else {
            x
        };
        z * row + x
    };
    for z in (0..end).step_by(step) {
        for x in (0..end).step_by(step) {
            let a = z * row + x;
            let b = a + step * row;
            let c = b + step;
            let d = a + step;
            let outer = [x == 0, z + step == end, x + step == end, z == 0];
            if !outer.contains(&true) {
                emit([a, b, d]);
                emit([d, b, c]);
                continue;
            }
            let corners = [a, b, c, d];
            let mut fan = |pivot, edge: usize| {
                let from = snap(corners[edge]);
                let to = snap(corners[(edge + 1) % 4]);
                if from == to {
                    return;
                }
                if outer[edge] && stride[edge] == 1 {
                    let at = |i| (from * (step - i) + to * i) / step;
                    for i in 0..step {
                        emit([pivot, at(i), at(i + 1)]);
                    }
                } else {
                    emit([pivot, from, to]);
                }
            };
            if let Some(edge) = (0..4).find(|&i| outer[i] && stride[i] > 1) {
                // Collapse the rim to parent nodes. Fan from the opposite
                // interior corner so long, thin triangles cannot fold over.
                let next = (edge + 1) % 4;
                let corner = if outer[next] { next } else { edge };
                let pivot = corners[(corner + 2) % 4];
                fan(pivot, corner);
                fan(pivot, (corner + 3) % 4);
            } else if step == 1 {
                emit([a, b, d]);
                emit([d, b, c]);
            } else {
                let mid = a + (step / 2) * (row + 1);
                for i in 0..4 {
                    fan(mid, i);
                }
            }
        }
    }
}

#[test]
fn all_levels_cover_the_patch_with_matching_border_segments() {
    use super::{CELL_M, PATCH};
    let mut cases = vec![
        (PATCH, 1, [1; 4]),
        (PATCH, 4, [1; 4]),
        (CELL_M, 8, [1; 4]),
        (CELL_M, 16, [1; 4]),
    ];
    for step in [8, 16] {
        for mask in 0..16 {
            let stride = [0, 1, 2, 3].map(|i| if mask & (1 << i) != 0 { step } else { 1 });
            cases.push((CELL_M, step, stride));
        }
    }
    for factor in [4, 8, 16] {
        for step in [1, 2, 4, 8].into_iter().filter(|s| 2 * s <= factor) {
            for mask in 0..16 {
                let stride = [0, 1, 2, 3].map(|i| if mask & (1 << i) != 0 { factor } else { 1 });
                cases.push((PATCH, step, stride));
            }
        }
    }
    for (width, step, stride) in cases {
        let row = usize::from(width) + 1;
        let mut area = 0;
        let mut edges = std::collections::BTreeMap::new();
        triangles(row, step, stride, |[a, b, c]| {
            let [p, q, r] =
                [a, b, c].map(|i| [i % row, i / row].map(|n| i32::try_from(n).unwrap_or(i32::MAX)));
            let twice = (q[1] - p[1]) * (r[0] - p[0]) - (q[0] - p[0]) * (r[1] - p[1]);
            assert!(twice > 0, "{p:?} {q:?} {r:?} step {step} border {stride:?}");
            area += twice;
            for (i, j) in [(a, b), (b, c), (c, a)] {
                *edges.entry([i.min(j), i.max(j)]).or_insert(0) += 1;
            }
        });
        assert_eq!(area, 2 * i32::from(width).pow(2));
        for ([i, j], n) in edges {
            let segment = if i % row == j % row && i % row == 0 {
                stride[0] * row
            } else if i / row == row - 1 {
                stride[1]
            } else if i % row == j % row && i % row == row - 1 {
                stride[2] * row
            } else if j / row == 0 {
                stride[3]
            } else {
                assert_eq!(n, 2, "unpaired edge {i}..{j}");
                continue;
            };
            assert_eq!(j - i, segment);
            assert_eq!(n, 1);
        }
    }
}

#[test]
fn regional_edges_match_across_levels_and_camera_cells() {
    use super::Key;
    for x in -14..=14 {
        for z in -14..=14 {
            let camera = [x, z];
            let a = Key::regional(0, [0, 0], camera);
            let east = Key::regional(1, [1, 0], camera);
            let south = Key::regional(1, [0, 1], camera);
            assert_eq!(a.rim[2], east.rim[0]);
            assert_eq!(a.rim[1], south.rim[3]);
        }
    }
    let far = Key::regional(0, [10, 10], [0, 0]);
    let mut count = 0;
    triangles(257, usize::from(far.step), far.rim.map(usize::from), |_| count += 1);
    assert_eq!(count, 512);
    let mut fine_rim = 0;
    triangles(257, 16, [1; 4], |_| fine_rim += 1);
    assert_eq!(fine_rim, 1592);
}
