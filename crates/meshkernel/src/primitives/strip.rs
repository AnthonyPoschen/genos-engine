use super::{turn, Mesh};

/// Extrude paired XY rails along Z. Each interval keeps one quad on each broad face.
/// The caller must keep distant intervals clear of each other.
///
/// # Errors
/// A missing interval, invalid depth, non-convex cell, reversed progression or exceeded face budget.
pub fn strip(sections: &[[f64; 4]], depth: f64, face_budget: usize) -> Result<Mesh, String> {
    beveled_strip(sections, depth, 0.0, face_budget)
}

/// Chamfer the four long edges by moving the corners along each section and Z.
///
/// # Errors
/// Refuses invalid strips and bevels that leave no flat surface.
pub fn beveled_strip(
    sections: &[[f64; 4]],
    depth: f64,
    bevel: f64,
    face_budget: usize,
) -> Result<Mesh, String> {
    let half = depth * 0.5;
    if !half.is_finite() || half <= 0.0 {
        return Err("strip needs positive finite depth".into());
    }
    if sections.len() < 2 {
        return Err("a strip needs at least two sections".into());
    }
    if !bevel.is_finite() || bevel < 0.0 || bevel >= half || (bevel > 0.0 && half - bevel >= half) {
        return Err(
            "strip bevel must be finite, nonnegative and leave a flat side within depth".into(),
        );
    }
    let sides = if bevel > 0.0 { 8 } else { 4 };
    let faces = (sections.len() - 1) * sides + sides - 2;
    if faces > face_budget {
        return Err(format!(
            "strip needs {faces} faces, only {face_budget} remain under max_faces"
        ));
    }
    let [ax, ay, bx, by] = sections[0];
    let swap = turn([ax, ay], [bx, by], [sections[1][0], sections[1][1]]) < 0.0;
    let rails = |[x, y, u, v]: [f64; 4]| {
        if swap {
            [[u, v], [x, y]]
        } else {
            [[x, y], [u, v]]
        }
    };
    for (i, pair) in sections.windows(2).enumerate() {
        let [a, b] = rails(pair[0]);
        let [c, d] = rails(pair[1]);
        let corners = [a, b, d, c, a, b];
        for triple in corners.windows(3) {
            let area = turn(triple[0], triple[1], triple[2]);
            if !area.is_finite() || area <= 0.0 {
                return Err(format!("strip sections[{i}] and [{}] must form a convex quad consistent with the first interval", i + 1));
            }
        }
    }
    let mut mesh = Mesh::new();
    let mut prev = Vec::new();
    for (index, &section) in sections.iter().enumerate() {
        let [[x, y], [u, v]] = rails(section);
        let width = (u - x).hypot(v - y);
        let ring = if bevel == 0.0 {
            vec![[x, y, -half], [u, v, -half], [u, v, half], [x, y, half]]
        } else {
            if !width.is_finite() || width <= 2.0 * bevel {
                return Err(format!(
                    "strip sections[{index}] must be wider than twice the bevel"
                ));
            }
            let dx = (u - x) / width * bevel;
            let dy = (v - y) / width * bevel;
            let flat_half = half - bevel;
            let inset_a = [x + dx, y + dy];
            let inset_b = [u - dx, v - dy];
            let forward = |[px, py]: [f64; 2], [qx, qy]: [f64; 2]| {
                (qx - px) * (u - x) + (qy - py) * (v - y) > 0.0
            };
            if !forward([x, y], inset_a) || !forward(inset_a, inset_b) || !forward(inset_b, [u, v])
            {
                return Err(format!("strip sections[{index}] loses bevel precision"));
            }
            vec![
                [inset_a[0], inset_a[1], -half],
                [inset_b[0], inset_b[1], -half],
                [u, v, -flat_half],
                [u, v, flat_half],
                [inset_b[0], inset_b[1], half],
                [inset_a[0], inset_a[1], half],
                [x, y, flat_half],
                [x, y, -flat_half],
            ]
        };
        let next: Vec<_> = ring.into_iter().map(|p| mesh.add_vertex(p)).collect();
        if index == 0 {
            cap(&mut mesh, &next, width > depth, false);
        } else {
            for i in 0..sides {
                let adjacent = (i + 1) % sides;
                mesh.push_face(vec![prev[adjacent], prev[i], next[i], next[adjacent]]);
            }
        }
        if index + 1 == sections.len() {
            cap(&mut mesh, &next, width > depth, true);
        }
        prev = next;
    }
    Ok(mesh)
}

fn cap(mesh: &mut Mesh, ring: &[u64], wide: bool, reverse: bool) {
    let mut quad = |mut points: Vec<u64>| {
        if reverse {
            points.reverse();
        }
        mesh.push_face(points);
    };
    if ring.len() == 4 {
        quad(ring.to_vec());
        return;
    }
    let offset = if wide { 2 } else { 0 };
    for corners in [[7, 0, 1, 2], [7, 2, 3, 6], [6, 3, 4, 5]] {
        quad(corners.map(|i| ring[(i + offset) % 8]).to_vec());
    }
}
