use super::{
    geometry::{add, check, finish, max, mean, min, Mesh, Surface},
    read, root, Result,
};
use std::{collections::BTreeMap, path::Path};
pub fn run(docs: Option<&Path>, brk: &str) -> Result<()> {
    let path = |name: &str| match docs {
        Some(dir) => dir.join(format!("{name}.json")),
        None if name == "ak_rifle" => root().join("assets/meshes/ak_rifle.json"),
        None => root().join(format!("assets/meshes/ak/{name}.json")),
    };
    let mut body = Mesh::load(&path("ak_rifle"))?;
    let keys = read(root().join("assets/source/ak/build/keys.json"))?;
    let mut placed = BTreeMap::new();
    for slot in keys["assets/meshes/ak_rifle.json"]["slots"]
        .as_array()
        .ok_or("expected array")?
    {
        let slotname = slot["name"].as_str().ok_or("expected str")?;
        for o in slot["options"].as_array().ok_or("expected array")? {
            let name = Path::new(o["mesh"]["path"].as_str().ok_or("expected str")?)
                .file_stem()
                .ok_or("expected stem")?
                .to_str()
                .ok_or("expected str")?;
            let mut doc = Mesh::load(&path(name))?;
            let mut shift = body.socket(slotname);
            if brk == "seat" && name == "mag_rpk_40" {
                shift[1] -= 0.004;
            }
            if brk == "contact" && name == "stock_laminated" {
                shift[2] -= 0.005;
            }
            for p in &mut doc.points {
                *p = add(*p, shift);
            }
            placed.insert(name, (slotname, doc, shift));
        }
    }
    if brk == "selector" {
        for i in body.ids("selector_lever") {
            body.points[i][0] *= -1.;
        }
    }
    if brk == "sight" {
        for &i in &body.parts["front_sight_post"] {
            body.points[i][1] += 0.003;
        }
    }
    let mut failures = 0;
    dimensions(&body, &placed, &mut failures)?;
    contact(&body, &placed, &mut failures);
    overlap(&placed, &mut failures);
    finish(failures)
}
type Options<'a> = BTreeMap<&'a str, (&'a str, Mesh, [f64; 3])>;
fn dimensions(body: &Mesh, placed: &Options<'_>, failures: &mut usize) -> Result<()> {
    let opt = |n: &str| &placed[n].1;

    let mut report = |label: &str, ok: bool, detail: String| check(failures, label, ok, detail);
    let post = body.part("front_sight_post");
    let tip = post
        .iter()
        .rev()
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .ok_or("empty sight post")?;
    let line = add(
        opt("rear_sight").socket("sight_line"),
        placed["rear_sight"].2,
    );
    let seat = body.socket("magazine");
    let mag = opt("mag_steel_30").part("mag_body");
    let low = mag
        .iter()
        .min_by(|a, b| a[1].total_cmp(&b[1]))
        .ok_or("empty magazine")?;
    for (name, actual, want, tol) in [
        (
            "length",
            max(&opt("muzzle_brake").points, 2) - min(&opt("stock_laminated").points, 2),
            880.,
            8.8,
        ),
        (
            "barrel",
            max(&body.part("barrel"), 2) - min(&body.part("bolt_face"), 2),
            415.,
            8.3,
        ),
        ("sight radius", tip[2] - line[2], 378., 7.6),
        ("drop", seat[1] - low[1], 168., 6.),
        ("curve", low[2] - seat[2], 104.5, 8.),
    ] {
        let mm = actual * 1000.;
        report(
            "proportions",
            (mm - want).abs() <= tol,
            format!("{name} {mm:.1} mm, expected {want} ± {tol}"),
        );
    }
    let selector = mean(&body.family("selector_lever"), 0);
    let knob = min(&body.part("charging_handle"), 0);
    let catch = max(&body.part("mag_catch"), 2);
    report(
        "controls",
        selector < -0.0155,
        format!("selector x {selector}"),
    );
    report("controls", knob < -0.03, format!("handle x {knob}"));
    report(
        "controls",
        catch <= seat[2] + 0.0005,
        format!("catch z {catch}"),
    );
    let mut lugs = Vec::new();
    let mut tops = Vec::new();
    for name in ["mag_steel_30", "mag_bakelite_30", "mag_rpk_40"] {
        let m = opt(name);
        let lug = m.part("mag_rear_lug");
        lugs.push([mean(&lug, 2), mean(&lug, 1)]);
        tops.push([max(&m.part("mag_body"), 1), 0., 0.]);
        let y = max(&m.part("mag_feed_lips"), 1);
        report(
            "seat",
            y < min(&body.part("bolt"), 1) - 0.001,
            format!("{name} lips y {y}"),
        );
    }
    let spread = max(&tops, 0) - min(&tops, 0);
    report(
        "seat",
        spread <= 0.0002 && (tops[0][0] - seat[1]).abs() <= 0.0003,
        format!("magazine top spread {spread}"),
    );
    report(
        "seat",
        lugs.iter()
            .all(|l| (l[0] - lugs[0][0]).abs() + (l[1] - lugs[0][1]).abs() <= 0.0002)
            && (lugs[0][0] - catch).abs() <= 0.008,
        format!("rear lugs {lugs:?}"),
    );
    let mrad = (tip[1] - line[1]) / (tip[2] - line[2]) * 1000.;
    report(
        "sights",
        mrad.abs() <= 3.,
        format!("iron sight {mrad:.2} mrad"),
    );
    Ok(())
}
fn contact(body: &Mesh, placed: &Options<'_>, failures: &mut usize) {
    let opt = |n: &str| &placed[n].1;

    let mut report = |label: &str, ok: bool, detail: String| check(failures, label, ok, detail);
    for (name, (slot, doc, _)) in placed {
        let parts: &[&str] = match *slot {
            "stock" => &[
                "receiver",
                "rear_trunnion",
                "receiver_wall_low",
                "receiver_wall_rear",
                "dust_cover_rear",
            ],
            "handguard" => &[
                "front_trunnion",
                "receiver",
                "receiver_wall_front",
                "rear_sight_block",
                "lower_handguard_retainer",
                "handguard_retainer",
                "gas_tube",
            ],
            "rear_sight" => &["rear_sight_block"],
            "muzzle" => &["barrel"],
            "optic" => &["side_rail"],
            _ => continue,
        };
        let target = Surface::new(&mut body.triangles(parts));
        let gap = if *slot == "optic" {
            target.gap(&[doc.part("pso_mount"), doc.part("pso_mount_jaw")].concat())
        } else {
            target.gap(&doc.points)
        };
        report(
            "contact",
            gap <= 0.001,
            format!("{name} gap {:.2} mm", gap * 1000.),
        );
    }
    let scope = opt("optic_pso1").family("pso_body");
    let (z0, z1) = (min(&scope, 2), max(&scope, 2));
    let cover = [
        body.part("dust_cover"),
        body.part("rear_sight_block"),
        opt("rear_sight").points.clone(),
    ]
    .concat();
    let below = cover
        .iter()
        .filter(|p| p[2] >= z0 && p[2] <= z1)
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let gap = min(&scope, 1) - below;
    report("clear", gap >= 0.002, format!("optic clearance {gap}"));
    let height = opt("optic_pso1").socket("sight_line")[1] + placed["optic_pso1"].2[1] - below;
    report(
        "sights",
        height > 0.01,
        format!("optic line clearance {height}"),
    );
}
fn overlap(placed: &Options<'_>, failures: &mut usize) {
    let mut worst = (0, String::new());
    for (i, (a, (sa, ma, _))) in placed.iter().enumerate() {
        for (b, (sb, mb, _)) in placed.iter().skip(i + 1) {
            if sa == sb {
                continue;
            }
            for na in ma.parts.keys() {
                let pa = ma.part(na);
                for nb in mb.parts.keys() {
                    let pb = mb.part(nb);
                    let lo = [0, 1, 2].map(|k| min(&pa, k).max(min(&pb, k)) + 0.0002);
                    let hi = [0, 1, 2].map(|k| max(&pa, k).min(max(&pb, k)) - 0.0002);
                    if (0..3).any(|k| lo[k] >= hi[k]) {
                        continue;
                    }
                    let count = pa
                        .iter()
                        .chain(&pb)
                        .filter(|p| (0..3).all(|k| p[k] > lo[k] && p[k] < hi[k]))
                        .count();
                    if count > worst.0 {
                        worst = (count, format!("{a}:{na} x {b}:{nb}"));
                    }
                }
            }
        }
    }
    check(
        failures,
        "clear",
        worst.0 == 0,
        format!("{} overlapping vertices {}", worst.0, worst.1),
    );
}
