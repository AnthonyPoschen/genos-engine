use super::{Result, Vec3};
use genos_character::{
    geometry::{edges, mean},
    layer_gaps::Mesh,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
pub struct Band {
    pub label: &'static str,
    pub part: &'static str,
    pub span: (usize, usize),
    pub checked: &'static [usize],
}
pub fn bands(name: &str) -> Vec<Band> {
    let band = |label, part, span, checked| Band {
        label,
        part,
        span,
        checked,
    };
    match name {
        "pose_shoulder_raise" => vec![band("shoulder", "arm", (0, 7), &[1, 2, 3, 4])],
        "pose_elbow_120" => vec![band("elbow", "arm", (3, 13), &[5, 6, 10, 11])],
        "pose_forearm_twist_90" => vec![band("forearm", "arm", (9, 18), &[12, 13, 14, 15, 16, 17])],
        "pose_deep_squat" => vec![
            band("knee", "leg", (6, 16), &[7, 8, 14, 15]),
            band("thigh", "leg", (14, 20), &[16, 17, 18]),
        ],
        _ => {
            let mut v = vec![band("thumb", "thumb", (0, 21), &[4, 5, 7, 8, 13, 15])];
            for &digit in &genos_character::skin::FINGERS[1..] {
                v.push(band(digit, digit, (0, 25), &[2, 3, 10, 11, 13, 14, 17, 19]));
            }
            v
        }
    }
}
pub fn rings(mesh: &Mesh, part: &str, side: &str) -> Result<Vec<Vec<usize>>> {
    if matches!(part, "leg" | "arm") {
        let mut ids = mesh.direct(&format!("{part}_{side}"))?;
        ids.sort_by_key(|&i| mesh.ids[i]);
        if part == "leg" {
            ids.truncate(504);
        }
        return Ok(ids.chunks(24).map(<[_]>::to_vec).collect());
    }
    let mut adj = vec![vec![]; mesh.pos.len()];
    for (i, j) in edges(&mesh.faces) {
        adj[i].push(j);
        adj[j].push(i);
    }
    let ids: BTreeSet<_> = mesh
        .direct(&format!("hand_{side}_{part}"))?
        .into_iter()
        .collect();
    let mut queue = VecDeque::new();
    let mut seen = BTreeSet::new();
    for &i in &ids {
        if adj[i].iter().any(|v| !ids.contains(v)) {
            seen.insert(i);
            queue.push_back((i, 0));
        }
    }
    let mut result: Vec<Vec<usize>> = vec![];
    while let Some((i, k)) = queue.pop_front() {
        if k == result.len() {
            result.push(vec![]);
        }
        result[k].push(i);
        for &v in &adj[i] {
            if ids.contains(&v) && seen.insert(v) {
                queue.push_back((v, k + 1));
            }
        }
    }
    Ok(result)
}
fn links(face: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    face.iter()
        .copied()
        .zip(face.iter().copied().cycle().skip(1))
}
pub fn volume(faces: &[Vec<usize>], pos: &[Vec3], keep: &BTreeSet<usize>) -> Result<f64> {
    let mut directed = BTreeSet::new();
    let mut total = 0.;
    for f in faces.iter().filter(|f| f.iter().all(|v| keep.contains(v))) {
        let count = if f.len() == 4 { 4 } else { 1 };
        for start in 0..count {
            let at = |i: usize| pos[f[(start + i) % f.len()]];
            for i in 2..f.len() {
                total += at(0).dot(at(i - 1).cross(at(i))) / if count == 4 { 4. } else { 1. };
            }
        }
        directed.extend(links(f));
    }
    let next: BTreeMap<_, _> = directed
        .iter()
        .filter(|&&(a, b)| !directed.contains(&(b, a)))
        .copied()
        .collect();
    let mut seen = BTreeSet::new();
    for &start in next.keys() {
        let mut ring = vec![];
        let mut i = start;
        while seen.insert(i) {
            ring.push(i);
            i = *next.get(&i).ok_or("open boundary")?;
        }
        if !ring.is_empty() {
            let c = mean(&ring.iter().map(|&v| pos[v]).collect::<Vec<_>>());
            for (a, b) in links(&ring) {
                total += c.dot(pos[b].cross(pos[a]));
            }
        }
    }
    Ok(total.abs() / 6.)
}
pub fn area(faces: &[Vec<usize>], pos: &[Vec3], r: &[usize], next: &[usize]) -> f64 {
    let mut sum = Vec3::ZERO;
    for face in faces {
        if face.iter().any(|v| !r.contains(v) && !next.contains(v))
            || !face.iter().any(|v| next.contains(v))
        {
            continue;
        }
        for (a, b) in links(face) {
            if r.contains(&a) && r.contains(&b) {
                sum += pos[a].cross(pos[b]);
            }
        }
    }
    sum.length() * 0.5
}
