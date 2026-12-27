use genos_character_outfit::doc::{grid, rounded_box, wind, Doc};
use genos_character_outfit::{
    args, centre, fill_missing, json, linspace, ray_hits, save, BTreeMap, Body, Faces, Path,
    Result, Triangle, Vec3,
};
type Patch = (Vec<Vec3>, Faces);
fn rounded([nu, nv]: [usize; 2]) -> Vec<(f64, f64)> {
    let mut data = vec![];
    for t in linspace(-1., 1., nv + 1) {
        for s in linspace(-1., 1., nu + 1) {
            data.push((
                s * (1. - 0.275 * t * t).sqrt(),
                t * (1. - 0.275 * s * s).sqrt(),
            ));
        }
    }
    data
}
fn panel(tri: &[Triangle], sign: f64) -> Patch {
    let axis = Vec3::X * sign;
    let mut pts: Vec<_> = rounded([12, 14])
        .iter()
        .map(|&(s, t)| {
            Vec3::new(sign * 0.2, 1.15, 0.02)
                + Vec3::Z * s * 0.065
                + axis.cross(Vec3::Z) * t * 0.085
                + axis * 0.3
        })
        .collect();
    let mut h = ray_hits(&pts, &vec![-axis; pts.len()], tri, 0.6).0;
    fill_missing(&mut h);
    for (p, d) in pts.iter_mut().zip(h) {
        *p -= axis * (d - 0.0083);
    }
    (pts, grid(12, 14))
}
fn patch(
    tri: &[Triangle],
    [start, end]: [Vec3; 2],
    reference: Vec3,
    [lo, hi]: [f64; 2],
    [a0, a1]: [f64; 2],
    n: [usize; 2],
    offset: f64,
) -> Patch {
    let axis = (end - start).normalize();
    let radial = (reference - reference.dot(axis) * axis).normalize();
    let tangent = axis.cross(radial);
    let mut origins = vec![];
    let mut dirs = vec![];
    for (s, t) in rounded(n) {
        let angle = (a0 + a1 + s * (a1 - a0)) * 0.5;
        origins.push(start + axis * ((lo + hi + t * (hi - lo)) * 0.5));
        dirs.push(angle.cos() * radial + angle.sin() * tangent);
    }
    let mut h = ray_hits(&origins, &dirs, tri, 0.3).0;
    fill_missing(&mut h);
    for ((p, d), v) in origins.iter_mut().zip(&dirs).zip(h) {
        *p += *d * (v + offset);
    }
    let mut faces = grid(n[0], n[1]);
    wind(&origins, &mut faces, dirs[0]);
    (origins, faces)
}
fn sole(foot: &[Vec3]) -> Patch {
    let center = centre(foot.iter().copied()).with_y(0.);
    let mut xx = 0.;
    let mut zz = 0.;
    let mut xz = 0.;
    for p in foot {
        let d = *p - center;
        xx += d.x * d.x;
        zz += d.z * d.z;
        xz += d.x * d.z;
    }
    let angle = 0.5 * (2. * xz).atan2(xx - zz);
    let mut major = Vec3::new(angle.cos(), 0., angle.sin());
    if major.z < 0. {
        major = -major;
    }
    let minor = Vec3::new(-major.z, 0., major.x);
    let span = |axis: Vec3| {
        let lo = foot
            .iter()
            .map(|p| p.dot(axis))
            .fold(f64::INFINITY, f64::min);
        let hi = foot
            .iter()
            .map(|p| p.dot(axis))
            .fold(f64::NEG_INFINITY, f64::max);
        (hi - lo + 0.010, axis * f64::midpoint(hi, lo))
    };
    let (length, along) = span(major);
    let (width, across) = span(minor);
    let (mut pts, mut faces) = rounded_box(Vec3::new(width, 0.033, length), 12, 6.);
    for p in &mut pts {
        *p = along + across + minor * p.x + major * p.z + Vec3::Y * (p.y - 0.0285);
    }
    let outward = centre(faces[0].iter().map(|&i| pts[i])) - centre(pts.iter().copied());
    wind(&pts, &mut faces, outward);
    (pts, faces)
}
fn main() -> Result {
    let Some(a) = args("soldier-s2-patches DOCUMENT KITDIR OUT") else {
        return Ok(());
    };
    let [input, dir, out] = &a[..] else {
        return Err("expected document kitdir out".into());
    };
    let body = Body::load(input)?;
    let coat = body.triangles("coat")?;
    let armour = body.triangles("armour")?;
    let boots = body.tree("boots")?;
    let mut steps = vec![];
    let mut counts = BTreeMap::new();
    let mut add =
        |name: &str, (pts, faces): Patch, parent: &str, thickness: f64, material: &str| -> Result {
            let mut doc = Doc::default();
            doc.add("", &pts, &faces, None, None, None);
            let path = Path::new(dir).join(format!("{name}.json"));
            doc.write(name, &path)?;
            counts.insert(name.to_owned(), faces.len());
            steps
                .push(json!({"command":"import_document","path":path,"part":name,"parent":parent}));
            if thickness > 0. {
                steps.push(json!({"command":"select","mode":"face","by":"part","name":name}));
                steps.push(json!({"command":"select_solidify","thickness":thickness}));
            }
            steps.push(json!({"command":"set_part_material","name":name,"material":material}));
            Ok(())
        };
    for (sign, side) in [(1., "l"), (-1., "r")] {
        let sh = Vec3::new(sign * 0.184, 1.418, -0.006);
        let near = centre(
            body.part(&format!("arm_{side}"))?
                .iter()
                .map(|&i| body.pos[i])
                .filter(|p| (p.y - 1.218).abs() < 0.02),
        );
        let elbow = Vec3::new(sign * 0.374, 1.218, near.z);
        let dir = Vec3::new(sign * 0.7, 0.7, 0.);
        add(
            &format!("sleeve_pocket_{side}"),
            patch(
                &coat,
                [sh, elbow],
                dir,
                [0.10, 0.19],
                [-0.45, 0.70],
                [9, 9],
                0.005,
            ),
            "coat",
            0.004,
            "ocp_fabric",
        )?;
        add(
            &format!("shoulder_pad_{side}"),
            patch(
                &coat,
                [sh - (elbow - sh) * 0.15, elbow],
                dir + Vec3::Y * 0.6,
                [0., 0.12],
                [-1.1, 1.3],
                [16, 12],
                0.016,
            ),
            "armour",
            0.006,
            "ocp_cordura",
        )?;
        add(
            &format!("side_panel_{side}"),
            panel(&armour, sign),
            "armour",
            0.006,
            "ocp_cordura",
        )?;
        let foot: Vec<_> = boots
            .iter()
            .map(|&i| body.pos[i])
            .filter(|p| p.x * sign > 0. && p.y < -0.02)
            .collect();
        add(&format!("sole_{side}"), sole(&foot), "boots", 0., "rubber")?;
    }
    add(
        "collar",
        patch(
            &body.triangles("body")?,
            [Vec3::new(0., 1.49, 0.025), Vec3::new(0., 1.56, 0.05)],
            Vec3::Z,
            [0.012, 0.070],
            [0.45, std::f64::consts::TAU - 0.45],
            [22, 4],
            0.016,
        ),
        "coat",
        0.003,
        "ocp_fabric",
    )?;
    println!("{counts:?}");
    save(out, &json!(steps))
}
