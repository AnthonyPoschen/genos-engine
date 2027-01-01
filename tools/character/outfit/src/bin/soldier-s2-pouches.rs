use genos_character_outfit::doc::{rounded_box, Doc};
use genos_character_outfit::{
    args, centre, json, linspace, option, percentile, plane_normal, ray_hits, save, BTreeMap, Body,
    Path, Result, Set, Triangle, Vec3,
};
type Kind = (&'static str, [f64; 3], usize, &'static str, bool);
const KINDS: [Kind; 7] = [
    (
        "rifle_mag_pouch",
        [0.080, 0.125, 0.048],
        10,
        "ocp_cordura",
        true,
    ),
    ("ifak", [0.120, 0.130, 0.050], 9, "ocp_cordura", true),
    (
        "radio_pouch",
        [0.075, 0.150, 0.050],
        9,
        "coyote_cordura",
        true,
    ),
    (
        "admin_pouch",
        [0.200, 0.085, 0.028],
        8,
        "ocp_cordura",
        false,
    ),
    ("dump_pouch", [0.160, 0.080, 0.030], 8, "ocp_cordura", false),
    (
        "hydration_carrier",
        [0.220, 0.260, 0.050],
        10,
        "ocp_cordura",
        false,
    ),
    (
        "drop_holster",
        [0.110, 0.210, 0.055],
        8,
        "coyote_cordura",
        false,
    ),
];
fn build((name, [width, height, depth], n, _, flap): Kind, dir: &Path) -> Result<usize> {
    let mut doc = Doc::default();
    let (mut pts, f) = rounded_box(Vec3::new(width, height, depth), n, 8.);
    for p in &mut pts {
        p.z += depth / 2.;
        if name == "hydration_carrier" && p.z > 0.35 * depth {
            let u = (2. * p.x.abs() / width).min(1.);
            let v = (2. * p.y.abs() / height).min(1.);
            let dome = (1. - u.powf(2.5)) * (1. - v.powi(3));
            p.z = 0.35 * depth + (p.z - 0.35 * depth) * (0.35 + 0.95 * dome);
        }
    }
    doc.add("", &pts, &f, None, None, None);
    if flap {
        for (center, size) in [
            (
                [0., height / 2. + 0.002, depth / 2.],
                [width * 0.97, 0.005, depth * 0.97],
            ),
            (
                [0., height * 0.33, depth + 0.002],
                [width * 0.97, height * 0.36, 0.005],
            ),
        ] {
            let (mut pts, f) = rounded_box(size.into(), 3, 6.);
            for p in &mut pts {
                *p += Vec3::from_array(center);
            }
            doc.add("", &pts, &f, None, None, None);
        }
    }
    doc.write(name, dir.join(format!("{name}.json")))?;
    Ok(doc.faces.len())
}
fn seat(
    tris: &[Triangle],
    origin: Vec3,
    axis: Vec3,
    [width, height, _]: [f64; 3],
    gap: f64,
) -> Result<(Vec3, Vec3, f64)> {
    let mut origins = vec![];
    for x in linspace(-1., 1., 9) {
        for y in linspace(-1., 1., 9) {
            origins.push(
                origin
                    + Vec3::Y.cross(axis) * x * width / 2.
                    + Vec3::Y * y * height / 2.
                    + axis * 0.4,
            );
        }
    }
    let hits = ray_hits(&origins, &vec![-axis; origins.len()], tris, 0.8).0;
    let mid = percentile(
        hits.iter().copied().filter(|h| h.is_finite()).collect(),
        0.5,
    );
    let data: Vec<_> = origins
        .into_iter()
        .zip(hits)
        .filter(|(_, h)| (h - mid).abs() < 0.06)
        .map(|(p, h)| p - axis * h)
        .collect();
    if data.is_empty() {
        return Err("no mounting surface".into());
    }
    let center = centre(data.iter().copied());
    let mut normal = plane_normal(&data, axis);
    if normal.dot(axis) < 30_f64.to_radians().cos() {
        normal = axis;
    }
    let offset = data
        .iter()
        .map(|&p| (p - center).dot(normal))
        .fold(f64::NEG_INFINITY, f64::max)
        + gap;
    let rotation = axis.cross(normal);
    Ok((
        center + normal * offset,
        rotation.normalize_or_zero(),
        rotation.length().min(1.).asin().to_degrees(),
    ))
}
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-pouches DOCUMENT KITDIR OUT [--gap 0.002]") else {
        return Ok(());
    };
    let gap = option(&mut a, "--gap", 0.002)?;
    let [input, dir, out] = &a[..] else {
        return Err("expected document kitdir out".into());
    };
    let dir = Path::new(dir);
    let body = Body::load(input)?;
    let armour = body.triangles("armour")?;
    let thigh = body.triangles("trousers")?;
    let belt = body.mounts("belt,coat,armour", &Set::new())?;
    let mut counts = BTreeMap::new();
    for kind in KINDS {
        counts.insert(kind.0, build(kind, dir)?);
    }
    let mut c = vec![];
    for (name, index, mount, center, axis, deg) in [
        ("pouch_front_l", 0, &armour, [0.080, 1.195, 0.2], Vec3::Z, 0),
        ("pouch_front_c", 0, &armour, [0., 1.195, 0.2], Vec3::Z, 0),
        (
            "pouch_front_r",
            0,
            &armour,
            [-0.080, 1.195, 0.2],
            Vec3::Z,
            0,
        ),
        ("pouch_admin", 3, &armour, [0., 1.310, 0.2], Vec3::Z, 0),
        ("pouch_side_l", 1, &armour, [0.2, 1.150, 0.020], Vec3::X, 90),
        (
            "pouch_side_r",
            2,
            &armour,
            [-0.2, 1.150, 0.020],
            -Vec3::X,
            -90,
        ),
        ("pouch_dump", 4, &belt, [0.090, 1.024, -0.1], -Vec3::Z, 180),
        ("back", 5, &armour, [0., 1.250, -0.1], -Vec3::Z, 180),
        ("holster", 6, &thigh, [-0.15, 0.784, 0.030], -Vec3::X, -90),
    ] {
        let (kind, size, _, material, _) = KINDS[index];
        let (position, rotation, tilt) = seat(mount, center.into(), axis, size, gap)?;
        let at = position.map(|x| (x * 1e5).round_ties_even() / 1e5);
        c.push(json!({"command":"set_socket","name":name,"position":at}));
        c.push(json!({"command":"import_document","path":dir.join(format!("{kind}.json")),"part":name,"at":at}));
        c.push(json!({"command":"set_part_material","name":name,"material":material}));
        let mut rotate = |axis: Vec3, degrees: f64| {
            c.push(json!({"command":"select","mode":"face","by":"part","name":name}));
            c.push(json!({"command":"select_rotate","axis":axis,"degrees":degrees,"pivot":at}));
        };
        if deg != 0 {
            rotate(Vec3::Y, f64::from(deg));
        }
        if tilt > 0.05 {
            rotate(
                rotation.map(|x| (x * 1e6).round_ties_even() / 1e6),
                (tilt * 1e3).round_ties_even() / 1e3,
            );
        }
        println!("{name}: socket {at}, tilt {tilt:.1} deg");
    }
    let total = counts["ifak"]
        + counts["radio_pouch"]
        + counts["admin_pouch"]
        + counts["dump_pouch"]
        + 3 * counts["rifle_mag_pouch"];
    println!("faces: {counts:?} pouch set {total}");
    save(out, &json!(c))
}
