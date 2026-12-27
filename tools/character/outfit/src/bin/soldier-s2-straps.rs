//! The historical kit attaches the drop holster to a belt and thigh.
//! No item in this revision uses MOLLE, so the bands pass emits no commands.
use genos_character_outfit::doc::{grid, wind, Doc};
use genos_character_outfit::{
    args, bounds, centre, closest, hit, interp, json, num, plane_normal, save, Body, Path, Result,
    Set, Triangle, Vec3,
};
use std::f64::consts::{PI, TAU};
const HALF: f64 = 0.0125;
const LIFT: f64 = 0.0023;
const STEP: f64 = TAU / 48.;
fn ribbon(doc: &mut Doc, pts: &[Vec3], dir: Vec3) {
    let mut faces = grid(pts.len() / 2 - 1, 1);
    wind(pts, &mut faces, dir);
    doc.add("", pts, &faces, None, None, None);
}
fn drop_strap(doc: &mut Doc, body: &Body, skip: &Set, data: &[Vec3], origin: Vec3) -> Result {
    let mut axis = plane_normal(data, -Vec3::X);
    if axis.dot(-Vec3::X) < 30_f64.to_radians().cos() {
        axis = -Vec3::X;
    }
    let up = (Vec3::Y - axis * axis.y).normalize();
    let width = up.cross(axis);
    let top = data
        .iter()
        .map(|&p| (p - origin).dot(up))
        .fold(f64::NEG_INFINITY, f64::max);
    let belt = body.mounts("belt", skip)?;
    let base = body.mounts("belt,coat,trousers", skip)?;
    let Some(edge) = (0..450)
        .map(|i| 0.35 - f64::from(i) * 0.001)
        .find(|&s| hit(&belt, origin + up * s + axis * 0.06, -axis, 0.12).is_finite())
    else {
        println!("holster: no belt over it");
        return Ok(());
    };
    let mut path = vec![(0.015 - top, LIFT)];
    let mut offset = path[0].0 - 0.003;
    while offset > 0.075 - edge {
        path.push((offset, LIFT));
        offset -= 0.003;
    }
    path.extend([
        (0.075 - edge, LIFT),
        (0.045 - edge, LIFT + 0.0005),
        (0.004 - edge, LIFT + 0.0005),
    ]);
    let mut pts = vec![];
    for across in [-HALF, HALF] {
        for &(along, lift) in &path {
            let p = origin - up * along + width * across;
            let height = [-0.004, 0., 0.004]
                .iter()
                .map(|&d| {
                    let o = p + up * d + axis * 0.1;
                    o.dot(axis) - hit(&base, o, -axis, 0.2)
                })
                .fold(f64::NEG_INFINITY, f64::max);
            let h = if height.is_finite() {
                height
            } else {
                origin.dot(axis)
            };
            pts.push(p + axis * (h - p.dot(axis) + lift));
        }
    }
    ribbon(doc, &pts, axis);
    Ok(())
}
fn cut(tri: Triangle, y: f64, center: Vec3, strict: bool) -> Vec<Vec3> {
    let mut pts = vec![];
    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
        let dy = tri[j].y - tri[i].y;
        if strict && (tri[i].y < y) == (tri[j].y < y) || !strict && dy.abs() <= 1e-12 {
            continue;
        }
        let t = (y - tri[i].y) / dy;
        if (0.0..=1.).contains(&t) {
            pts.push(tri[i] + (tri[j] - tri[i]) * t - center);
        }
    }
    pts
}
fn angle(k: usize) -> f64 {
    -PI + (num(k) + 0.5) * STEP
}
fn direction(k: usize) -> Vec3 {
    Vec3::new(angle(k).cos(), 0., angle(k).sin())
}
fn uncovered(holster: &[Triangle], center: Vec3, y: f64) -> Vec<usize> {
    let mut covered = [false; 48];
    for yy in [y - HALF, y, y + HALF] {
        for &tri in holster {
            for p in cut(tri, yy, center, false) {
                for (k, flag) in covered.iter_mut().enumerate() {
                    *flag |= (p.z.atan2(p.x) - angle(k)).cos() > STEP.cos();
                }
            }
        }
    }
    let Some(last) = covered.iter().rposition(|&v| v) else {
        return (0..48).collect();
    };
    let mut best = vec![];
    let mut run = vec![];
    for i in 1..=48 {
        let k = (last + i) % 48;
        if covered[k] {
            if run.len() > best.len() {
                best = run;
            }
            run = vec![];
        } else {
            run.push(k);
        }
    }
    if best.is_empty() {
        (0..48).collect()
    } else {
        best
    }
}
fn radii(cloth: &[Triangle], center: Vec3, y: f64) -> Result<Vec<f64>> {
    let cross = |u: Vec3, v: Vec3| u.x * v.z - u.z * v.x;
    let mut data = [0_f64; 48];
    for &tri in cloth {
        let pts = cut(tri, y, center, true);
        let [start, end] = pts[..] else { continue };
        let edge = end - start;
        for (k, r) in data.iter_mut().enumerate() {
            let dir = direction(k);
            let den = cross(dir, edge);
            let distance = cross(start, edge) / den;
            let u = cross(start, dir) / den;
            if distance.is_finite() && (-1e-9..=1. + 1e-9).contains(&u) {
                *r = r.max(distance);
            }
        }
    }
    let table: Vec<_> = data
        .iter()
        .enumerate()
        .filter(|(_, r)| **r > 0.)
        .map(|(i, &r)| (num(i), r))
        .collect();
    if table.is_empty() {
        return Err("empty thigh cross-section".into());
    }
    Ok((0..48).map(|k| interp(num(k), &table)).collect())
}
fn leg_strap(doc: &mut Doc, body: &Body, skip: &Set, data: &[Vec3], side: f64) -> Result {
    let mut y = bounds(data).0.y + 0.035;
    for name in body.names.iter().filter(|n| n.starts_with("cargo_pocket")) {
        let pts: Vec<_> = body.tree(name)?.iter().map(|&i| body.pos[i]).collect();
        let (lo, hi) = bounds(&pts);
        if centre(pts).x * side > 0. && lo.y < y + HALF && hi.y > y - HALF {
            y = hi.y + 0.006 + HALF;
        }
    }
    let center = centre(
        body.tree("trousers")?
            .iter()
            .map(|&i| body.pos[i])
            .filter(|p| (p.y - y).abs() < 0.02 && p.x * side > 0.02),
    );
    let near = |names: &str| -> Result<Vec<Triangle>> {
        let mut tris = body.mounts(names, skip)?;
        tris.retain(|t| {
            let p = centre(*t);
            p.x * side > 0. && (p.y - y).abs() < 0.04
        });
        Ok(tris)
    };
    let cloth = near("trousers,coat")?;
    let run = uncovered(&near("holster")?, center, y);
    if run.len() < 2 {
        return Err("holster leaves no room for a thigh strap".into());
    }
    let mut pts = vec![];
    for yy in [y - HALF, y + HALF] {
        let radius = radii(&cloth, center, yy)?;
        for &k in &run {
            let mut p = center.with_y(yy) + direction(k) * (radius[k] + LIFT);
            let (distance, q) = closest(p, &cloth, 0.05);
            if distance.is_finite() && distance > 0. {
                p = q + (p - q).normalize() * LIFT;
            }
            pts.push(p);
        }
    }
    ribbon(doc, &pts, pts[0] - center.with_y(pts[0].y));
    Ok(())
}
fn main() -> Result {
    let Some(a) = args("soldier-s2-straps bands|straps DOCUMENT KITDIR OUT") else {
        return Ok(());
    };
    let [mode, input, dir, out] = &a[..] else {
        return Err("expected mode document kitdir out".into());
    };
    let body = Body::load(input)?;
    if !matches!(mode.as_str(), "bands" | "straps") {
        return Err("unknown mode".into());
    }
    if mode == "bands" || !body.parts.contains_key("holster") {
        return save(out, &json!([]));
    }
    let skip: Set = body
        .parts
        .iter()
        .filter(|(n, _)| n.starts_with("molle_") || n.starts_with("strap_"))
        .flat_map(|(_, vs)| vs.iter().copied())
        .collect();
    let data: Vec<_> = body.tree("holster")?.iter().map(|&i| body.pos[i]).collect();
    let origin = centre(data.iter().copied());
    let mut doc = Doc::default();
    drop_strap(&mut doc, &body, &skip, &data, origin)?;
    leg_strap(&mut doc, &body, &skip, &data, origin.x.signum())?;
    let path = Path::new(dir).join("strap_holster.json");
    doc.write("strap_holster", &path)?;
    println!("strap_holster: {} quads", doc.faces.len());
    save(
        out,
        &json!([{"command":"import_document","path":path,"part":"strap_holster","parent":"holster"},{"command":"select","mode":"face","by":"part","name":"strap_holster"},{"command":"select_solidify","thickness":0.0015},{"command":"set_part_material","name":"strap_holster","material":"nylon_webbing"}]),
    )
}
