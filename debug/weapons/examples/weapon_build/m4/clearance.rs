use super::{seats, Placed, Value};
use crate::geometry::{check, max, mean, min, sub, Mesh, P};

fn touches(a: &Placed, b: &Placed) -> bool {
    a.samples
        .iter()
        .any(|&p| b.surface.nearest(p, 0.001) < 0.001)
}
pub fn collide(rifle: &Mesh, options: &[Placed], fails: &mut usize) {
    let mut count = 0;
    let mut hits = Vec::new();
    for (i, a) in options.iter().enumerate() {
        for b in options.iter().skip(i + 1) {
            if a.slot == b.slot || a.slot == "magazine" || b.slot == "magazine" {
                continue;
            }
            count += 1;
            if touches(a, b) {
                hits.push(format!("{} + {}", a.label, b.label));
            }
        }
    }
    check(
        fails,
        "collide options",
        hits.is_empty(),
        format!("{count} pairs, closer than 1 mm {hits:?}"),
    );
    let rail = rifle.family("ras_rail_top_teeth");
    let (z0, z1, top) = (min(&rail, 2), max(&rail, 2), max(&rail, 1));
    let mut held = Vec::new();
    for item in options
        .iter()
        .filter(|o| !o.nested() && matches!(o.slot.as_str(), "optic_offset" | "rail_top"))
    {
        let foot: Vec<_> = item
            .samples
            .iter()
            .copied()
            .filter(|p| {
                p[1] <= top + 0.003
                    && p[0].abs() <= 0.0125
                    && p[2] >= z0 - 0.01
                    && p[2] <= z1 + 0.01
            })
            .collect();
        let (a, b) = (min(&foot, 2), max(&foot, 2));
        let (first, last) = ((a - z0) * 100., (b - z0) * 100.);
        check(
            fails,
            "rail section",
            !foot.is_empty() && a >= z0 - 0.0005 && b <= z1 + 0.0005,
            format!("{} slots {}..{}", item.label, first.floor(), last.floor()),
        );
        held.push((item, first.floor(), last.floor()));
    }
    let mut pairs = 0;
    let mut shared = Vec::new();
    for (i, &(a, start, end)) in held.iter().enumerate() {
        for &(b, lo, hi) in held.iter().skip(i + 1) {
            if a.slot == b.slot {
                continue;
            }
            pairs += 1;
            if lo <= end && hi >= start {
                shared.push(format!("{} + {}", a.label, b.label));
            }
        }
    }
    check(
        fails,
        "top rail sections",
        pairs > 0 && shared.is_empty(),
        format!("{pairs} pairs, overlaps {shared:?}"),
    );
    let mut blocked = Vec::new();
    for optic in options
        .iter()
        .filter(|o| matches!(o.slot.as_str(), "optic" | "optic_offset"))
    {
        let lens = optic.matching(&["lens", "window", "aperture"]);
        if lens.is_empty() {
            continue;
        }
        let (x, y, z) = (mean(&lens, 0), mean(&lens, 1), max(&optic.points, 2));
        for rail in options.iter().filter(|o| o.slot.starts_with("rail")) {
            if rail
                .samples
                .iter()
                .any(|p| p[2] > z && p[2] < 0.526 && (p[0] - x).hypot(p[1] - y) < 0.002)
            {
                blocked.push(format!("{} blocks {}", rail.label, optic.label));
            }
        }
    }
    check(
        fails,
        "sight lines",
        blocked.is_empty(),
        format!("blocked {blocked:?}"),
    );
}

pub fn offset(rifle: &Mesh, options: &[Placed], sights: &[Value], fails: &mut usize) {
    let roll = sights
        .iter()
        .find(|s| s["slot"] == "optic_offset")
        .and_then(|s| s["roll_deg"].as_f64())
        .unwrap_or(f64::NAN);
    let stroke = handle_stroke(rifle);
    let grips: Vec<_> = ["grip_r", "foregrip_l"]
        .iter()
        .filter(|&&name| rifle.sockets.contains_key(name))
        .map(|&n| rifle.socket(n))
        .collect();
    let mut tested = 0;
    for optic in options.iter().filter(|o| o.nested()) {
        let parent = optic.label.split('/').next().unwrap_or_default();
        let Some(mount) = options.iter().find(|o| o.label == parent) else {
            check(fails, "offset", false, parent);
            continue;
        };
        seats::contact(optic, &mount.surface, fails);
        if optic.slot != "optic_offset" {
            continue;
        }
        tested += 1;
        let [x, y, z] = optic.forward;
        let off = x.hypot(y).atan2(z) * 1000.;
        let cant = (-optic.up[0]).atan2(optic.up[1]).to_degrees();
        check(
            fails,
            "offset line",
            off <= 1. && (cant - 45.).abs() <= 1. && (cant + roll).abs() <= 1.,
            format!(
                "{} {off:.2} mrad, cant {cant:.2}°, roll {roll}°",
                optic.label
            ),
        );
        let mut near = Vec::new();
        let mut blocked = Vec::new();
        for other in options
            .iter()
            .filter(|o| o.slot != "optic_offset" && o.slot != "magazine")
        {
            if touches(optic, other) || touches(mount, other) {
                near.push(&other.label);
            }
            if other.slot == "optic" {
                let lens = other.matching(&["lens_front", "window", "aperture"]);
                if lens.is_empty() {
                    continue;
                }
                let (x, y, z) = (mean(&lens, 0), mean(&lens, 1), max(&lens, 2));
                let radius = ((max(&lens, 1) - min(&lens, 1)) * 0.5).max(0.003);
                if optic
                    .samples
                    .iter()
                    .chain(&mount.samples)
                    .any(|p| p[2] > z && (p[0] - x).hypot(p[1] - y) < radius)
                {
                    blocked.push(&other.label);
                }
            }
        }
        check(
            fails,
            "offset clear",
            near.is_empty(),
            format!("{} close to {near:?}", optic.label),
        );
        check(
            fails,
            "offset view",
            blocked.is_empty(),
            format!("{} blocks {blocked:?}", optic.label),
        );
        let gap = |pts: &[P]| optic.surface.gap(pts).min(mount.surface.gap(pts));
        let dh = gap(&stroke);
        let dg = gap(&grips);
        check(
            fails,
            "offset hands",
            dh >= 0.001 && dg >= 0.04,
            format!(
                "{} stroke {:.2} mm, grips {:.2} mm",
                optic.label,
                dh * 1000.,
                dg * 1000.
            ),
        );
    }
    check(
        fails,
        "offset",
        tested > 0,
        format!("{tested} mounted sights"),
    );
}

fn handle_stroke(rifle: &Mesh) -> Vec<[f64; 3]> {
    let handle = [
        rifle.family("charging_handle"),
        rifle.family("charging_handle_latch"),
    ]
    .concat();
    (0..=16)
        .flat_map(|i| {
            handle
                .iter()
                .map(move |&p| sub(p, [0., 0., f64::from(i) * 0.005]))
        })
        .collect()
}
