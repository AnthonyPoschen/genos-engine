use super::{
    body::Body,
    math::{bary, cross, index, number, sub, Face, Plane, Point},
    Result,
};
use std::collections::{BTreeMap, HashMap};
pub struct Chart {
    pub solid: usize,
    pub triangles: Vec<usize>,
    pub plane: Vec<Plane>,
    size: [f64; 2],
}
fn patches(tris: &[Face], ids: &[usize]) -> Vec<Vec<usize>> {
    let mut shared = HashMap::<(usize, usize), usize>::new();
    let mut adjacent = vec![Vec::new(); ids.len()];
    for (i, &id) in ids.iter().enumerate() {
        let tri = tris[id];
        for k in 0..3 {
            let edge = (tri[k], tri[(k + 1) % 3]);
            if let Some(&other) = shared.get(&(edge.1, edge.0)) {
                adjacent[i].push(other);
                adjacent[other].push(i);
            }
            shared.insert(edge, i);
        }
    }
    let mut groups = Vec::new();
    let mut seen = vec![false; ids.len()];
    for i in 0..ids.len() {
        if seen[i] {
            continue;
        }
        let mut group = vec![i];
        seen[i] = true;
        let mut next = 0;
        while next < group.len() {
            for &j in &adjacent[group[next]] {
                if !seen[j] {
                    seen[j] = true;
                    group.push(j);
                }
            }
            next += 1;
        }
        groups.push(group.into_iter().map(|i| ids[i]).collect());
    }
    groups
}
fn range(tri: Plane, axis: [f64; 2]) -> (f64, f64) {
    let p = tri.map(|[u, v]| u * axis[0] + v * axis[1]);
    (
        p.into_iter().fold(f64::INFINITY, f64::min),
        p.into_iter().fold(f64::NEG_INFINITY, f64::max),
    )
}
fn intersects(a: Plane, b: Plane) -> bool {
    for tri in [a, b] {
        for i in 0..3 {
            let prev = tri[(i + 2) % 3];
            let axis = [prev[1] - tri[i][1], tri[i][0] - prev[0]];
            let (lo, hi) = range(a, axis);
            let (min, max) = range(b, axis);
            if hi.min(max) - lo.max(min) <= 1e-9 {
                return false;
            }
        }
    }
    true
}
fn overlap(planes: &[Plane]) -> bool {
    let mut boxes: Vec<_> = planes
        .iter()
        .map(|&p| (range(p, [1., 0.]), range(p, [0., 1.]), p))
        .collect();
    boxes.sort_unstable_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    for (i, &((_, right), (lo, hi), tri)) in boxes.iter().enumerate() {
        for &((left, _), (bottom, top), other) in &boxes[i + 1..] {
            if left >= right {
                break;
            }
            if bottom < hi && top > lo && intersects(tri, other) {
                return true;
            }
        }
    }
    false
}
fn layers(tris: &[[Point; 3]], mut ids: Vec<usize>, axis: usize, out: &mut Vec<Vec<usize>>) {
    let plane: Vec<_> = ids
        .iter()
        .map(|&i| tris[i].map(|p| [p[(axis + 1) % 3], p[(axis + 2) % 3]]))
        .collect();
    if !overlap(&plane) {
        out.push(ids);
        return;
    }
    let depth = |i: usize| tris[i].iter().map(|p| p[axis]).sum::<f64>() / 3.;
    ids.sort_by(|&a, &b| depth(a).total_cmp(&depth(b)));
    let second = ids.split_off(ids.len().div_ceil(2));
    layers(tris, ids, axis, out);
    layers(tris, second, axis, out);
}

pub fn charts(body: &Body) -> Vec<Chart> {
    let mut result = Vec::new();
    let mut start = 0;
    for (solid, s) in body.solids.iter().enumerate() {
        let weight = match s.part.as_str() {
            "hand_l" | "hand_r" | "glove_l" | "glove_r" => 2.25,
            "tee" | "shorts" | "sock_l" | "sock_r" | "leg_l" | "leg_r" => 0.78,
            _ if matches!(s.finish.as_str(), "eye" | "portrait" | "ear") => 2.66,
            _ => 1.,
        };
        let tris: Vec<_> = s
            .triangles
            .iter()
            .map(|tri| tri.map(|k| s.points[k]))
            .collect();
        let mut views = BTreeMap::<i32, Vec<usize>>::new();
        for (i, &[a, b, c]) in tris.iter().enumerate() {
            let normal = cross(sub(b, a), sub(c, a));
            let axis = (0..3)
                .rev()
                .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
                .unwrap_or_default();
            let side = [1, 2, 3][axis] * if normal[axis] < 0. { -1 } else { 1 };
            views.entry(side).or_default().push(i);
        }
        for (side, selected) in views {
            let axis = usize::try_from(side.abs() - 1).unwrap_or_default();
            let mut groups = Vec::new();
            for patch in patches(&s.triangles, &selected) {
                layers(&tris, patch, axis, &mut groups);
            }
            for ids in groups {
                let mut plane: Vec<Plane> = ids
                    .iter()
                    .map(|&i| {
                        tris[i].map(|p| {
                            [
                                p[(axis + 1) % 3] * f64::from(side.signum()),
                                -p[(axis + 2) % 3],
                            ]
                        })
                    })
                    .collect();
                let lo = [0, 1].map(|i| {
                    plane
                        .iter()
                        .flatten()
                        .map(|p| p[i])
                        .fold(f64::INFINITY, f64::min)
                });
                let mut size = [0_f64; 2];
                for p in plane.iter_mut().flatten() {
                    for i in 0..2 {
                        p[i] = (p[i] - lo[i]) * weight;
                        size[i] = size[i].max(p[i]);
                    }
                }
                result.push(Chart {
                    solid,
                    triangles: ids.iter().map(|i| i + start).collect(),
                    plane,
                    size,
                });
            }
        }
        start += tris.len();
    }
    result.sort_by(|a, b| b.size[1].total_cmp(&a.size[1]));
    result
}
pub fn pack(groups: &[Chart], size: usize) -> Result<(f64, Vec<[usize; 4]>)> {
    let arrange = |scale: f64| {
        let mut x = 0;
        let mut y = 0;
        let mut height = 0;
        let mut layout = Vec::new();
        for chart in groups {
            let [w, h] = chart.size.map(|d| index((d * scale).ceil()) + 10);
            if x + w > size {
                y += height;
                x = 0;
                height = 0;
            }
            if y + h > size || w > size {
                return None;
            }
            layout.push([x, y, w, h]);
            x += w;
            height = height.max(h);
        }
        Some(layout)
    };
    let (mut lo, mut hi) = (0., 4.);
    for _ in 0..16 {
        let mid = f64::midpoint(lo, hi);
        if arrange(mid).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    println!(
        "{} charts, {lo:.2} px/mm cloth, {:.2} px/mm portrait",
        groups.len(),
        lo * 2.66
    );
    Ok((lo, arrange(lo).ok_or("atlas too small")?))
}
pub fn raster(plane: Plane, mut emit: impl FnMut(usize, usize, Point)) {
    let [xs, ys] = [0, 1].map(|i| {
        let coords = plane.map(|p| p[i]);
        let low = coords.into_iter().fold(f64::INFINITY, f64::min).floor();
        let high = coords.into_iter().fold(f64::NEG_INFINITY, f64::max).ceil();
        index(low)..=index(high)
    });
    for y in ys {
        for x in xs.clone() {
            if let Some(weights) = bary(plane, [number(x) + 0.5, number(y) + 0.5]) {
                if weights.iter().all(|&w| w >= -1e-8) {
                    emit(x, y, weights);
                }
            }
        }
    }
}
pub fn check(uv: &[Plane], size: usize) -> Result<usize> {
    let mut occupied = vec![false; size * size];
    let mut repeats = 0;
    for &plane in uv {
        if !plane.iter().flatten().all(|v| (0.0..=1.).contains(v)) {
            return Err("UV outside atlas".into());
        }
        raster(plane.map(|p| p.map(|x| x * number(size))), |x, y, w| {
            if w.iter().all(|&v| v > 1e-6) && std::mem::replace(&mut occupied[y * size + x], true) {
                repeats += 1;
            }
        });
    }
    let covered = occupied.iter().filter(|&&v| v).count();
    if covered == 0 || repeats > 0 {
        return Err(format!("atlas covers {covered} texels with {repeats} repeats").into());
    }
    println!("Atlas covers {covered} texel interiors without overlap");
    Ok(covered)
}

#[test]
fn shared_diagonal_and_overlapping_islands() -> Result<()> {
    let first = [[0., 0.], [1., 0.], [1., 1.]];
    let other = [[0., 0.], [1., 1.], [0., 1.]];
    assert_eq!(check(&[first, other], 8)?, 56);
    assert!(check(&[first, first], 8).is_err_and(|e| e.to_string().contains("28 repeats")));
    let leg = [[0., 0., 0.], [0., 0., 1.], [0., 1., 0.]];
    let mut groups = vec![];
    layers(
        &[leg, leg.map(|[_, y, z]| [1., y, z])],
        vec![0, 1],
        0,
        &mut groups,
    );
    assert_eq!(groups, [vec![0], vec![1]]);
    Ok(())
}
