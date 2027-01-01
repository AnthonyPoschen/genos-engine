use clap::Parser;
use genos_character::{
    geometry::{axis, bounds, mean, meet, Surface},
    layer_gaps::{load, Mesh},
    Result, Vec3,
};
use std::{path::PathBuf, process::ExitCode};
/// Compare the body with the soldier landmark targets in assets/source/soldier/SPEC.md.
#[derive(Parser)]
struct Args {
    /// Native mesh JSON
    document: PathBuf,
}
fn legs(s: &Surface) -> Result<[Vec3; 3]> {
    let mut joints = vec![];
    for (start, n, sign) in [(0.4, 40, 1.), (0.05, 16, -1.)] {
        let (height, pt) = (0..n)
            .map(|i| {
                let y = start + f64::from(i) * ((start + 0.005) - start);
                let points = s
                    .cut(Vec3::Y * y, Vec3::Y)
                    .into_iter()
                    .filter(|p| p.x > 0.012 && p.x < 0.3)
                    .collect::<Vec<_>>();
                (y, points)
            })
            .filter(|(_, p)| !p.is_empty())
            .min_by(|a, b| {
                let score = |p: &[Vec3]| {
                    let (lo, hi) = bounds(p);
                    sign * (hi.x - lo.x)
                };
                score(&a.1).total_cmp(&score(&b.1))
            })
            .ok_or("missing leg section")?;
        let (lo, hi) = bounds(&pt);
        joints.push(Vec3::new(
            if sign > 0. {
                mean(&pt).x
            } else {
                lo.x.midpoint(hi.x)
            },
            height,
            lo.z.midpoint(hi.z),
        ));
    }
    let mid: Vec<_> = s
        .cut(Vec3::Y * 0.9, Vec3::Y)
        .into_iter()
        .filter(|p| p.x.abs() < 0.01)
        .collect();
    let (lo, hi) = bounds(&mid);
    Ok([
        joints[0],
        joints[1],
        Vec3::new(joints[0].x, 0.9, lo.z.midpoint(hi.z)),
    ])
}
fn segments(m: &Mesh, s: &Surface) -> Result<usize> {
    let rings = m.points("arm_l")?.chunks(24).map(mean).collect::<Vec<_>>();
    if rings.len() < 18 {
        return Err("missing arm rings".into());
    }
    let (upper, dir) = axis(&rings[2..8]);
    let (fore, lower) = axis(&rings[9..18]);
    let cut = s.cut(Vec3::Z * upper.z, Vec3::Z);
    let height = cut
        .iter()
        .filter(|p| p.y > 1.38 && (p.x - 0.2155).abs() < 0.004)
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    let g = Vec3::new(0.2155 - 0.018, height - 0.030, upper.z);
    let shoulder = upper + dir * (g - upper).dot(dir);
    let elbow = meet(upper, dir, fore, lower);
    let wrist = mean(&m.points("hand_l_wrist_ring")?);
    let z = s
        .cut(Vec3::Y * 1.445, Vec3::Y)
        .iter()
        .filter(|p| (p.x - 0.025).abs() < 0.004)
        .map(|p| p.z)
        .fold(f64::NEG_INFINITY, f64::max);
    let sternum = Vec3::new(0.025, 1.445, z - 0.018);
    let [knee, ankle, hip] = legs(s)?;
    let mut failures = 0;
    for (name, length, target, low, high) in [
        ("upper arm", shoulder.distance(elbow), 0.31, 0.29, 0.33),
        ("forearm", wrist.distance(elbow), 0.26, 0.24, 0.28),
        ("clavicle", shoulder.distance(sternum), 0.17, 0.14, 0.19),
        ("thigh", knee.distance(hip), 0.43, 0.4, 0.46),
        ("shin", ankle.distance(knee), 0.41, 0.38, 0.44),
    ] {
        let ok = (low..=high).contains(&length);
        failures += usize::from(!ok);
        println!(
            "{name:16} {length:.3}/{target:.2} ({low:.2} to {high:.2}) {}",
            flag(ok)
        );
    }
    println!(
        "joints: glenohumeral {shoulder:.3} elbow {elbow:.3} wrist {wrist:.3} sc {sternum:.3}"
    );
    Ok(failures)
}
fn flag(ok: bool) -> &'static str {
    if ok {
        "ok"
    } else {
        "OUT"
    }
}
fn main() -> Result<ExitCode> {
    let m = load(&Args::parse().document)?;
    let s = Surface::new(&m, m.faces.clone());
    let (lo, hi) = bounds(&m.pos);
    let height = hi.y - lo.y;
    let mut bad = usize::from((height - 1.78).abs() > 0.01);
    println!(
        "height {height:.4} (target 1.780 +-0.01) {}",
        flag(bad == 0)
    );
    let section = |y, xmin, xmax| {
        let pts: Vec<_> = s
            .cut(Vec3::Y * y, Vec3::Y)
            .into_iter()
            .filter(|p| p.x >= xmin && p.x <= xmax)
            .collect();
        let (low, high) = bounds(&pts);
        high - low
    };
    bad += check_widths(&section);
    bad += check_rest(&m, &section);
    bad += segments(&m, &s)?;
    if bad == 0 {
        println!("PASS");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("FAIL ({bad} out of range)");
        Ok(ExitCode::FAILURE)
    }
}
fn check_widths(section: &impl Fn(f64, f64, f64) -> Vec3) -> usize {
    let mut bad = 0;
    for (name, y, (xmin, xmax), width, depth, tol) in [
        ("neck", 1.53, (-0.1, 0.1), 0.128, 0., 0.10),
        ("chest", 1.26, (-0.2, 0.2), 0.336, 0.265, 0.08),
        ("waist", 1.08, (-0.22, 0.22), 0.302, 0.241, 0.08),
        ("iliac crest", 1.00, (-0.22, 0.22), 0.312, 0.244, 0.08),
        ("hip", 0.92, (-0.25, 0.25), 0.346, 0.262, 0.08),
        ("thigh top (one)", 0.77, (0.0, 0.25), 0.172, 0.194, 0.10),
        ("mid thigh (one)", 0.62, (0.0, 0.25), 0.145, 0.165, 0.10),
        ("knee (one)", 0.47, (0.0, 0.25), 0.107, 0.115, 0.10),
        ("calf (one)", 0.36, (0.0, 0.25), 0.125, 0.13, 0.10),
        ("ankle (one)", 0.11, (0.0, 0.25), 0.066, 0.085, 0.12),
    ] {
        let extent = section(y, xmin, xmax);
        let w = (extent.x - width).abs() <= tol * width;
        let d = depth == 0. || (extent.z - depth).abs() <= tol * depth;
        bad += usize::from(!w) + usize::from(!d);
        print!(
            "{name:16} y={y:.2} width {:.3}/{width:.3} {}",
            extent.x,
            flag(w)
        );
        if depth != 0. {
            print!(" depth {:.3}/{depth:.3} {}", extent.z, flag(d));
        }
        println!();
    }
    bad
}
fn check_rest(m: &Mesh, section: &impl Fn(f64, f64, f64) -> Vec3) -> usize {
    let mut bad = 0;
    let acro = m
        .pos
        .iter()
        .filter(|p| p.x.abs() > 0.15 && p.x.abs() < 0.26 && p.z.abs() < 0.08 && p.y > 1.3)
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    let front: Vec<_> = m
        .pos
        .iter()
        .filter(|p| p.x.abs() < 0.004 && p.z > 0. && p.y > 1.38 && p.y < 1.62)
        .collect();
    let chin = front
        .iter()
        .filter(|p| p.z > 0.13 && p.y > 1.5)
        .map(|p| p.y)
        .fold(f64::INFINITY, f64::min);
    let neck = front
        .iter()
        .filter(|p| p.y > chin - 0.04 && p.y < chin - 0.02)
        .map(|p| p.z)
        .fold(f64::NEG_INFINITY, f64::max);
    let notch = front
        .iter()
        .filter(|p| p.y < chin - 0.03 && p.z > neck + 0.02)
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    let feet: Vec<_> = m
        .pos
        .iter()
        .filter(|p| p.y < 0.06 && p.x > 0.)
        .copied()
        .collect();
    let (toe, heel) = bounds(&feet);
    let size = heel - toe;
    for (name, v, min, max) in [
        ("acromion height", acro, 1.445, 1.475),
        (
            "shoulder breadth",
            section(acro - 0.015, -0.3, 0.3).x,
            0.38,
            0.44,
        ),
        ("neck front length", chin - notch, 0.09, 0.13),
        ("head breadth", section(1.7, -0.2, 0.2).x, 0.145, 0.168),
    ] {
        let ok = (min..=max).contains(&v);
        bad += usize::from(!ok);
        println!("{name:16} {v:.3} {}", flag(ok));
    }
    let ok = (size.z - 0.27).abs() <= 0.015 && (size.x - 0.1).abs() <= 0.012;
    println!(
        "foot             length {:.3}/0.270 breadth {:.3}/0.100 {}",
        size.z,
        size.x,
        flag(ok)
    );
    bad += usize::from(!ok);
    bad
}
