use super::{
    degrees, ear::ray, json, mix, number, rounded, seam::Field, smooth, table, Point, Reference,
    Result, Value, Vec3,
};
struct Spoke {
    rows: Vec<Vec3>,
    free: f64,
    keep: f64,
    skin: Option<(f64, [Vec3; 2])>,
}
fn spoke(reference: &Reference, field: &Field, k: usize) -> Spoke {
    let shape = reference.shape;
    let start = reference.origin;
    let tip = reference.spokes[k];
    let axis = (tip - start).normalize();
    let length = tip.distance(start);
    let bowl = ray(start, axis, &reference.concha)
        .unwrap_or(0.7 * length)
        .min(length - 3.);
    let angle = degrees(tip);
    let free = table(&shape.free, angle, 1);
    let rim = table(&shape.rim, angle, 1);
    let strength = table(&shape.rim, angle, 2);
    let at = |t| start + axis * t;
    let base = mix(
        0.7,
        rim - 1.2 * strength - 0.8 * (1. - strength) - (3. + 0.6 * (1. - strength)) + 0.6,
        free,
    );
    let edge = (rim - 1.2 * strength - 1.5 * (1. - strength))
        .max(base + 0.4)
        .max(shape.edge_lift + 0.3);
    let crest = rim + 1.5 * strength - 0.6 * (1. - strength);
    let lip = rim - 0.8 * strength - 0.2 * (1. - strength);
    let outer = length - 1.8 * (1. - free);
    let peak = outer - 1.2_f64.min(0.08 * length);
    let inner = outer - (2.4 + 0.3 * strength).min(0.16 * length);
    let floor = 0.1 * length;
    let front = front_profile(
        reference,
        at,
        free,
        strength,
        [outer, peak, inner, floor],
        [edge, crest, lip],
    );
    let face = |t| {
        if t < inner {
            reference.lift(at(t))
        } else {
            crest.max(lip)
        }
    };
    let under = |t, h: f64, gap: f64| if t < length { h.min(face(t) - gap) } else { h };
    let back = |f, t, h| {
        let p = at(length - 1.4 * f).lerp(at(t), free);
        let mut z = mix(mix(shape.edge_lift, edge, f), h, free);
        let depth = (p - start).dot(axis);
        if depth < length - 0.3 {
            z -= free * (z - face(depth) + 1.2).max(0.);
        }
        p.extend(z)
    };
    let middle = f64::midpoint(bowl, length);
    let mut rows = vec![
        back(0., bowl - 1.5, 0.8),
        back(
            1. / 3.,
            bowl + 1.5,
            under(bowl + 1.5, reference.outer(at(bowl)) - 3., 2.).max(0.55),
        ),
        back(
            2. / 3.,
            middle,
            under(middle, reference.outer(at(middle)) - 2.5, 2.5).max(0.6),
        ),
        back(1., length - 0.5, under(length - 0.5, base, 2.).max(0.7)),
    ];
    rows.extend(front.iter().map(|&(t, h)| at(t).extend(h)));
    rows.push(at(floor).extend(reference.lift(at(floor))));
    let keep = (free / shape.seam_free).min(1.);
    let mut skin = None;
    if keep < 1. {
        let band = length - inner;
        let band_pos = |i: usize| {
            -shape.seam_out + (band + shape.seam_out) * (number(i) / 6.).powf(shape.seam_grade)
        };
        let anchor = at(length - band_pos(0));
        let blend = smooth(keep / shape.seam_attach);
        rows[0] = field.at(anchor).lerp(rows[0], blend);
        let dir = (reference.holes[k].truncate() - anchor).normalize();
        skin = Some((blend, shape.seam_skin.map(|d| field.at(anchor + d * dir))));
        for (i, row) in rows.iter_mut().enumerate().take(16).skip(1) {
            let depth = if i <= 6 {
                band_pos(i)
            } else {
                length - front[i - 4].0
            };
            let mut new = field.at(at(length - depth));
            new.z = mix(new.z, row.z, smooth((depth - band) / 3.));
            *row = new.lerp(*row, keep);
        }
    }
    Spoke {
        rows,
        free,
        keep,
        skin,
    }
}
fn skin_rows(reference: &Reference, spokes: &[Spoke], attachment: &[Vec3]) -> [Vec<Vec3>; 2] {
    let shape = reference.shape;
    let roots = shape.root();
    let center = attachment.iter().sum::<Vec3>() / 12.;
    let mut rows = [vec![], vec![]];
    for (i, &anchor) in attachment.iter().enumerate() {
        let spoke = &spokes[2 * i];
        let mut mid = roots[2 * i].lerp(anchor, 0.65);
        mid.x = mix(mid.x, shape.head_x(mid.z) + 0.001, spoke.free);
        let mut fillet = mid.lerp(anchor, 0.6);
        fillet.x = mix(fillet.x, shape.head_x(fillet.z) + 0.0011, spoke.free);
        if let Some((keep, samples)) = spoke.skin {
            mid = reference.place(samples[0]).lerp(mid, keep);
            fillet = reference.place(samples[1]).lerp(fillet, keep);
        }
        let tangent = attachment[(i + 1) % 12] - attachment[(i + 11) % 12];
        let mut normal = Vec3::X.cross(tangent).normalize();
        if normal.dot(anchor - center) < 0. {
            normal = -normal;
        }
        let outward = Point::new(normal.y, normal.z);
        for (j, mut p) in [mid, fillet].into_iter().enumerate() {
            let delta = Point::new(p.y - anchor.y, p.z - anchor.z);
            let limit = shape.skin_turn_max.to_radians();
            let angle = outward.angle_to(delta);
            if angle.abs() > limit {
                let dir =
                    Point::from_angle(angle.clamp(-limit, limit)).rotate(outward) * delta.length();
                p.y = anchor.y + dir.x;
                p.z = anchor.z + dir.y;
            }
            rows[j].push(rounded(p));
        }
    }
    rows
}
pub fn rings(reference: &Reference, out: &mut Value) -> Result<()> {
    let field = Field::new(reference);
    let mut spokes: Vec<_> = (0..24).map(|k| spoke(reference, &field, k)).collect();
    for _ in 0..4 {
        for row in 0..16 {
            let step = if row == 0 { 2 } else { 1 };
            let heights: Vec<_> = spokes.iter().map(|s| s.rows[row].z).collect();
            for (i, spoke) in spokes.iter_mut().enumerate().step_by(step) {
                let avg = f64::midpoint(heights[(i + step) % 24], heights[(i + 24 - step) % 24]);
                spoke.rows[row].z = mix(heights[i], avg, 0.5 * (1. - spoke.free) * spoke.keep);
            }
        }
    }
    let ring = |row: usize, step| {
        spokes
            .iter()
            .step_by(step)
            .map(|s| reference.place(s.rows[row]))
            .collect::<Vec<_>>()
    };
    let attachment = ring(0, 2);
    let [mid, fillet] = skin_rows(reference, &spokes, &attachment);
    let score = |k| ((degrees(reference.spokes[k]) - 15.).rem_euclid(360.) - 180.).abs();
    let slit = (0..24)
        .step_by(4)
        .min_by(|&i, &j| score(i).total_cmp(&score(j)))
        .ok_or("ear slit")?;
    out["ear_skin_mid"] = json!(mid);
    out["ear_skin_fillet"] = json!(fillet);
    out["ear_attach"] = json!(attachment);
    out["ear_rings"] = json!((1..=15).map(|i| ring(i, 1)).collect::<Vec<_>>());
    out["ear_floor"] = json!(ring(16, 2));
    out["ear_centre"] = json!([reference.place(
        reference
            .origin
            .extend(reference.lift(reference.origin) - 0.3)
    )]);
    out["ear_free"] = json!(spokes
        .iter()
        .map(|s| (s.free * 1000.).round() / 1000.)
        .collect::<Vec<_>>());
    out["ear_rim_ring"] = json!(3);
    out["ear_slit"] = json!(slit);
    Ok(())
}
fn front_profile(
    reference: &Reference,
    at: impl Fn(f64) -> Point,
    free: f64,
    strength: f64,
    [outer, peak, inner, floor]: [f64; 4],
    [edge, crest, lip]: [f64; 3],
) -> Vec<(f64, f64)> {
    let height = |t, h: f64| {
        if strength < 0.5 {
            h.max(reference.lift(at(t)))
        } else {
            h
        }
    };
    let mut front = vec![
        (outer, edge),
        (peak, height(peak, crest)),
        (inner, height(inner, lip)),
    ];
    for i in 1..=9 {
        let t = mix(inner, floor, f64::from(i) / 10.);
        front.push((t, reference.lift(at(t))));
    }
    if free < 0.6 {
        for i in 1..front.len() {
            let (pos, h) = front[i - 1];
            let limit = 1.4 * (pos - front[i].0).abs();
            front[i].1 = front[i].1.clamp(h - limit, h + limit);
        }
    }
    for (t, h) in &mut front {
        let cap = edge + reference.cap(at(*t));
        *h = mix(h.min(cap), *h, free);
    }
    front
}
