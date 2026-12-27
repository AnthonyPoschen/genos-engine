use super::{sample, HashSet, Placed};
use crate::geometry::{check, max, mean, min, quantile, Mesh, Surface, P};
use num_traits::ToPrimitive;
pub fn trigger(rifle: &Mesh, fails: &mut usize) {
    let t = rifle.family("trigger");
    let top = max(&t, 1) - 0.0015;
    let bottom = min(&t, 1) + 0.0008;
    let bins: Vec<_> = (0..=12)
        .map(|i| top + (bottom - top) * f64::from(i) / 12.)
        .collect();
    let edge: Vec<_> = bins
        .windows(2)
        .filter_map(|b| {
            let z = t
                .iter()
                .filter(|p| p[1] <= b[0] && p[1] >= b[1])
                .map(|p| p[2])
                .max_by(f64::total_cmp)?;
            Some((f64::midpoint(b[0], b[1]), z))
        })
        .collect();
    if edge.len() < 3 {
        check(fails, "trigger", false, "too few points");
        return;
    }
    let (ya, za) = edge[0];
    let (yb, zb) = edge[edge.len() - 1];
    let (k, depth) = edge
        .iter()
        .map(|&(y, z)| za + (y - ya) * (zb - za) / (yb - ya) - z)
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or_default();
    let (y0, z0) = edge[k.saturating_sub(1)];
    let (y1, z1) = edge[(k + 1).min(edge.len() - 1)];
    let angle = ((z1 - z0) / (y1 - y0)).atan().abs().to_degrees();
    let tip = zb - edge[k].1;
    check(
        fails,
        "trigger",
        depth >= 0.0005 && tip > 0.001 && angle <= 20.,
        format!(
            "concavity {:.2} mm, tip {:.2} mm, push {angle:.1}°",
            depth * 1000.,
            tip * 1000.
        ),
    );
}
pub fn contact(option: &Placed, target: &Surface, fails: &mut usize) {
    let (axis, sign) = if option.nested() {
        (1, -1.)
    } else {
        match option.slot.as_str() {
            "optic" | "optic_offset" => (1, -1.),
            "rail_top" | "rail_side" | "rail_side_r" => (0, -1.),
            "muzzle" => (2, -1.),
            "foregrip" => (1, 1.),
            _ => {
                check(fails, "seat", false, &option.label);
                return;
            }
        }
    };
    let mesh = &option.mesh;
    let words: &[&str] = if option.nested() {
        &["clamp", "jaw"]
    } else {
        &["clamp", "mount", "jaw", "bushing"]
    };
    let mut ids: HashSet<_> = mesh
        .parts
        .keys()
        .filter(|name| words.iter().any(|w| name.contains(w)))
        .flat_map(|n| mesh.ids(n))
        .collect();
    if ids.is_empty() && !option.nested() {
        ids.extend(0..option.points.len());
    }
    let local = |i: usize| mesh.points[i][axis] * sign;
    let edge = ids
        .iter()
        .map(|&i| local(i))
        .fold(f64::NEG_INFINITY, f64::max);
    ids.retain(|&i| local(i) >= edge - 0.001);
    let tris: Vec<_> = mesh
        .tris
        .iter()
        .copied()
        .filter(|tri| tri.iter().all(|i| ids.contains(i)))
        .collect();
    let face = if tris.is_empty() {
        ids.iter().map(|&i| option.points[i]).collect()
    } else {
        sample(&option.points, &tris, 0.0003)
    };
    let z: Vec<_> = face.iter().map(|p| p[2]).collect();
    let (q0, q1) = (quantile(z.clone(), 0.25), quantile(z, 0.75));
    let mut near = 0;
    let mut distance = f64::INFINITY;
    let mut a = false;
    let mut b = false;
    for &p in &face {
        let d = target.nearest(p, 0.003);
        distance = distance.min(d);
        if d <= 0.002 {
            near += 1;
        }
        if d <= 0.001 {
            a |= p[2] <= q0;
            b |= p[2] >= q1;
        }
    }
    let fraction = f64::from(near) / face.len().to_f64().unwrap_or_default();
    let ends = (a && b) || option.slot == "muzzle";
    check(
        fails,
        "seat",
        distance <= 0.0005 && ends && (option.nested() || fraction >= 0.3),
        format!(
            "{} nearest {:.3} mm, {:.1}% within 2 mm, ends {ends}",
            option.label,
            distance * 1000.,
            fraction * 100.
        ),
    );
}

fn magazine(rifle: &Mesh, opt: &Placed, fails: &mut usize) {
    let well = rifle.family("magwell");
    let seat = max(&well, 1) - 0.003;
    let release = rifle.family("mag_release");
    let body = opt.matching(&["_body"]);
    let top = max(&body, 1);
    let ids: HashSet<_> = rifle
        .parts
        .keys()
        .filter(|n| n.starts_with("magwell"))
        .flat_map(|n| rifle.ids(n))
        .collect();
    let tris: Vec<_> = rifle
        .tris
        .iter()
        .copied()
        .filter(|tri| tri.iter().all(|i| ids.contains(i)))
        .collect();
    let mut mouth = sample(&rifle.points, &tris, 0.0004);
    let mut mag = sample(&opt.points, &opt.mesh.tris, 0.0004);
    for pts in [&mut mag, &mut mouth] {
        pts.sort_unstable_by(|a, b| a[2].total_cmp(&b[2]));
    }
    let (low, high) = (min(&well, 2), max(&well, 2));
    let y = (0..20)
        .map(|i| {
            min(
                column(
                    &mouth,
                    low + 0.003 + (high - low - 0.006) * f64::from(i) / 19.,
                ),
                1,
            )
        })
        .sum::<f64>()
        / 20.;
    let mut head: Vec<_> = mag
        .iter()
        .copied()
        .filter(|p| (p[1] - y).abs() < 0.002)
        .collect();
    if head.is_empty() {
        head.extend(mag.iter().copied().filter(|p| p[1] >= top - 0.003));
    }
    let mut z = low.max(min(&head, 2)) + 0.0005;
    let end = high.min(max(&head, 2)) - 0.0005;
    let mut gap = f64::NEG_INFINITY;
    while z < end {
        let edge = min(column(&mouth, z), 1);
        if let Some(below) = column(&mag, z)
            .iter()
            .map(|p| p[1])
            .filter(|&v| v <= edge + 0.0005)
            .max_by(f64::total_cmp)
        {
            gap = gap.max(edge - below);
        }
        z += 0.00025;
    }
    let notch = opt.matching(&["catch_notch"]);
    let fits = mean(&notch, 0) > 0.
        && (1..3).all(|i| {
            (min(&notch, i) - 0.0005..=max(&notch, i) + 0.0005).contains(&mean(&release, i))
        });
    check(
        fails,
        "seat",
        fits && (top - seat).abs() <= 0.001 && gap.is_finite() && gap <= 0.001,
        format!(
            "{} top {:.2} mm, gap {:.2} mm, notch {fits}",
            opt.label,
            (top - seat) * 1000.,
            gap * 1000.
        ),
    );
}

pub fn run(rifle: &Mesh, options: &[Placed], fails: &mut usize) {
    let target = Surface::new(
        &mut rifle
            .tris
            .iter()
            .map(|tri| tri.map(|i| rifle.points[i]))
            .filter(|t| min(t, 2) > -0.12)
            .collect::<Vec<_>>(),
    );
    for opt in options.iter().filter(|o| !o.nested()) {
        if opt.slot == "magazine" {
            magazine(rifle, opt, fails);
        } else {
            contact(opt, &target, fails);
        }
    }
}

fn column(pts: &[P], z: f64) -> &[P] {
    &pts[pts.partition_point(|p| p[2] <= z - 0.0004)..pts.partition_point(|p| p[2] < z + 0.0004)]
}
