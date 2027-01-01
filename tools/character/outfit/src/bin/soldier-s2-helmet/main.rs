use genos_character_outfit::doc::{rounded_box, sphere, Doc};
use genos_character_outfit::{
    args, edges, fill_missing, hit, json, num, option, points, rim_height, save, tris, Body, Faces,
    Result, Set, Triangle, Vec3,
};
mod chinstrap;
const CENTER: Vec3 = Vec3::new(0., 1.665, 0.060);
fn radius(tri: &[Triangle], dir: Vec3, reach: f64) -> f64 {
    for jitter in [0., 1e-5, -1e-5, 3e-5] {
        let direction = if jitter == 0. {
            dir
        } else {
            (dir + Vec3::new(0.57, 0.31, -0.76) * jitter).normalize()
        };
        let h = hit(tri, CENTER, direction, reach);
        if h.is_finite() {
            return h;
        }
    }
    f64::INFINITY
}
fn dome(
    head: &[Triangle],
    hair: &[Triangle],
    dirs: &[Vec3],
    faces: &Faces,
    outer: f64,
    smooth: usize,
) -> Vec<Triangle> {
    let mut h: Vec<_> = dirs
        .iter()
        .map(|&dir| {
            let skin = radius(head, dir, 0.25);
            let hair = radius(hair, dir, 0.25);
            if hair.is_finite() {
                skin.max(hair)
            } else {
                skin
            }
        })
        .collect();
    let mut neighbors = vec![Set::new(); dirs.len()];
    for face in faces {
        for (i, j) in edges(face) {
            neighbors[i].insert(j);
            neighbors[j].insert(i);
        }
    }
    let known: Vec<_> = h.iter().map(|v| v.is_finite()).collect();
    fill_missing(&mut h);
    let avg = |values: &[f64], i: usize| {
        neighbors[i].iter().map(|&j| values[j]).sum::<f64>() / num(neighbors[i].len())
    };
    for _ in 0..60 {
        h = (0..dirs.len())
            .map(|i| if known[i] { h[i] } else { avg(&h, i) })
            .collect();
    }
    let need: Vec<_> = h.iter().map(|&v| v + outer).collect();
    h.clone_from(&need);
    for _ in 0..smooth {
        h = (0..dirs.len())
            .map(|i| need[i].max(f64::midpoint(h[i], avg(&h, i))))
            .collect();
    }
    let pts: Vec<_> = dirs.iter().zip(h).map(|(&d, r)| CENTER + d * r).collect();
    points(&pts, &tris(faces))
}
fn shell(tri: &[Triangle], dirs: &[Vec3], mut faces: Faces) -> (Vec<Vec3>, Faces) {
    faces.retain(|f| f.iter().all(|&i| dirs[i].y >= -1e-9));
    let used: Set = faces.iter().flatten().copied().collect();
    let mut pts = vec![];
    let mut remap = vec![0; dirs.len()];
    for i in used {
        remap[i] = pts.len();
        let d = dirs[i];
        let az = d.with_y(0.).normalize_or_zero();
        let rim = ((rim_height(az) - CENTER.y) / 0.125)
            .clamp(-0.9, 0.9)
            .asin();
        let project = |el: f64| az * el.cos() + Vec3::Y * el.sin();
        let dir = if (d.y - 1.).abs() < 1e-9 {
            d
        } else {
            project(rim + d.y.clamp(-1., 1.).asin() * (1. - rim / std::f64::consts::FRAC_PI_2))
        };
        let mut p = CENTER + dir * radius(tri, dir, 0.4);
        if d.y.abs() < 1e-9 {
            let (mut lo, mut hi) = (-1.2, 1.2);
            for _ in 0..30 {
                let el = f64::midpoint(lo, hi);
                let dir = project(el);
                let r = radius(tri, dir, 0.4);
                if !r.is_finite() {
                    break;
                }
                p = CENTER + dir * r;
                if p.y > rim_height(dir) {
                    hi = el;
                } else {
                    lo = el;
                }
            }
        }
        pts.push(p);
    }
    for i in faces.iter_mut().flatten() {
        *i = remap[*i];
    }
    (pts, faces)
}
fn wrapped(tri: &[Triangle], direction: Vec3, size: Vec3, lift: f64) -> (Vec<Vec3>, Faces) {
    let axis = direction.normalize();
    let up = (Vec3::Y - axis.y * axis).normalize();
    let across = up.cross(axis);
    let (mut pts, faces) = rounded_box(size, 4, 8.);
    let origin = CENTER + axis * radius(tri, axis, 0.4);
    for p in &mut pts {
        let radial = (origin + p.x * across + p.y * up - CENTER).normalize();
        let z = p.z + size.z / 2.;
        *p = CENTER
            + radial * (radius(tri, radial, 0.4) + lift + if z < 0.3 * size.z { 0. } else { z });
    }
    (pts, faces)
}
fn main() -> Result {
    let Some(mut a)=args("soldier-s2-helmet DOCUMENT OUT [--n 24] [--outer 0.029] [--seat 0.0015] [--strap 0.0013] [--smooth 40]") else{return Ok(())};
    let n = option(&mut a, "--n", 24)?;
    let outer = option(&mut a, "--outer", 0.029)?;
    let seat = option(&mut a, "--seat", 0.0015)?;
    let strap = option(&mut a, "--strap", 0.0013)?;
    let smooth = option(&mut a, "--smooth", 40)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let b = Body::load(input)?;
    let ears = &b.tree("ear_l").unwrap_or_default() | &b.tree("ear_r").unwrap_or_default();
    let head = b.mounts("head", &ears)?;
    let hair = b.triangles("hair")?;
    let (dirs, quads) = sphere(n);
    let tri = dome(&head, &hair, &dirs, &quads, outer, smooth);
    let (pts, faces) = shell(&tri, &dirs, quads);
    let mut doc = Doc::default();
    doc.add(
        "helmet_shell",
        &pts,
        &faces,
        None,
        Some("ocp_fabric"),
        Some([0.42, 0.40, 0.31]),
    );
    let mut inner = ears.clone();
    for name in &b.names {
        if matches!(name.as_str(), "lips" | "jaw" | "nostril_l" | "nostril_r")
            || name.starts_with("eye_")
            || name.starts_with("eyeball_")
        {
            inner.extend(b.tree(name)?);
        }
    }
    let mut surface = b.mounts("body", &inner)?;
    surface.extend(hair);
    let arms = b.mounts("temple_l,temple_r", &Set::new())?;
    let ear_pts: Vec<_> = ears.iter().map(|&i| b.pos[i]).collect();
    let shell_inner = |v: Vec3| {
        let dir = (v - CENTER).normalize();
        CENTER + dir * (radius(&tri, dir, 0.4) - 0.008 - seat)
    };
    let count = chinstrap::build(&mut doc, &surface, &arms, &ear_pts, strap, &shell_inner);
    save(
        format!("{out}.thickness.json"),
        &json!({"chin_strap":0.002,"chin_buckle":0.004,"chin_cup":0.003}),
    )?;
    for (name, direction, size, material) in [
        (
            "nvg_shroud",
            [0., 0.66, 1.],
            [0.064, 0.044, 0.010],
            "anodized_aluminium",
        ),
        (
            "rail_l",
            [1., 0.62, 0.06],
            [0.096, 0.022, 0.009],
            "polymer_tan",
        ),
        (
            "rail_r",
            [-1., 0.62, 0.06],
            [0.096, 0.022, 0.009],
            "polymer_tan",
        ),
        (
            "counterweight",
            [0., 0.18, -1.],
            [0.076, 0.050, 0.020],
            "coyote_cordura",
        ),
    ] {
        let (pts, f) = wrapped(&tri, direction.into(), size.into(), seat);
        doc.add(name, &pts, &f, None, Some(material), None);
    }
    doc.write("helmet", out)?;
    println!(
        "helmet: {} shell faces, strap {count}, rim y front {:.3}",
        faces.len(),
        rim_height(Vec3::Z)
    );
    Ok(())
}
