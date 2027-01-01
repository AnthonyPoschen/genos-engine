use clap::Parser;
use genos_character::{
    layer_gaps::{load, Mesh},
    Result, Vec3,
};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    process::ExitCode,
};
/// Check side and midline kinks, outline bumps and torso quad rows.
#[derive(Parser)]
struct Args {
    /// Body JSON document
    document: PathBuf,
    /// Emit measurements as JSON
    #[arg(long)]
    json: bool,
}
type Profile = Vec<(f64, f64)>;
fn kink(rows: &[(f64, f64)]) -> (f64, Option<f64>) {
    let angle = |i: usize| (rows[i].1 - rows[i - 1].1).atan2(rows[i].0 - rows[i - 1].0);
    let turn = |i: usize| (angle(i + 1) - angle(i)).to_degrees();
    let mut worst = (0., None);
    for (i, row) in rows
        .iter()
        .enumerate()
        .take(rows.len().saturating_sub(3))
        .skip(3)
    {
        let score = (turn(i) - turn(i - 2).midpoint(turn(i + 2))).abs();
        if score > worst.0 {
            worst = (score, Some(row.0));
        }
    }
    worst
}
fn round(v: f64) -> f64 {
    (v * 1000.).round_ties_even() / 1000.
}
fn bumps(rows: &[(f64, f64)], sign: f64) -> Vec<f64> {
    rows.windows(13)
        .filter(|w| {
            let z = sign * w[6].1;
            w[4..9].iter().all(|p| z >= sign * p.1) && z - sign * w[0].1.midpoint(w[12].1) > 0.0015
        })
        .map(|w| round(w[6].0))
        .collect()
}
fn profiles(m: &Mesh, limb: &BTreeSet<usize>) -> (Profile, Profile, Profile) {
    let edges = genos_character::geometry::edges(
        &m.faces
            .iter()
            .filter(|f| !f.iter().all(|i| limb.contains(i)))
            .cloned()
            .collect::<Vec<_>>(),
    );
    let mut middle: Vec<_> = m
        .pos
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            !limb.contains(i) && p.x.abs() < 1e-5 && p.z > 0. && (0.9..=1.42).contains(&p.y)
        })
        .map(|(_, p)| (p.y, p.z))
        .collect();
    middle.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let (mut front, mut back, mut mid) = (vec![], vec![], vec![]);
    for i in 0..104 {
        let y = 0.9 + f64::from(i) * 0.005;
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for &(a, b) in &edges {
            let (p, q) = (m.pos[a], m.pos[b]);
            if (p.y - y) * (q.y - y) < 0. {
                let cross = p + (q - p) * ((y - p.y) / (q.y - p.y));
                if cross.x.abs() < 0.2 {
                    low = low.min(cross.z);
                    high = high.max(cross.z);
                }
            }
        }
        if low.is_finite() {
            front.push((y, high));
            back.push((y, low));
        }
        if let Some(pair) = middle
            .windows(2)
            .find(|r| r[0].0 <= y && y <= r[1].0 && r[0].0 < r[1].0)
        {
            let ((ya, za), (yb, zb)) = (pair[0], pair[1]);
            mid.push((y, za + (y - ya) / (yb - ya) * (zb - za)));
        }
    }
    (front, back, mid)
}
fn band(m: &Mesh, limb: &BTreeSet<usize>) -> (f64, Option<Vec3>) {
    let quads: Vec<_> = m
        .faces
        .iter()
        .filter(|f| f.len() == 4 && !f.iter().any(|i| limb.contains(i)))
        .collect();
    let key = |i: usize, k: usize| {
        let a = quads[i][k];
        let b = quads[i][(k + 1) % 4];
        (a.min(b), a.max(b))
    };
    let mut edges = HashMap::<_, Vec<usize>>::new();
    let mut normals = vec![];
    for (i, q) in quads.iter().enumerate() {
        let mut n = Vec3::ZERO;
        for k in 0..4 {
            edges.entry(key(i, k)).or_default().push(i);
            let p = m.pos[q[k]];
            let next = m.pos[q[(k + 1) % 4]];
            let d = p - next;
            let sum = p + next;
            n += Vec3::new(d.y * sum.z, d.z * sum.x, d.x * sum.y);
        }
        normals.push(n.normalize_or_zero());
    }
    let mut worst = (0., None);
    for (i, q) in quads.iter().enumerate() {
        let center = q.iter().map(|&v| m.pos[v]).sum::<Vec3>() * 0.25;
        if center.x.abs() >= 0.12 || center.z <= 0. || center.y <= 0.95 || center.y >= 1.37 {
            continue;
        }
        let neighbor = |k| {
            edges[&key(i, k)]
                .iter()
                .find(|&&j| j != i)
                .map(|&j| normals[j])
        };
        for k in 0..2 {
            if let (Some(left), Some(right)) = (neighbor(k), neighbor(k + 2)) {
                let delta = (left - 2. * normals[i] + right).length().to_degrees();
                if delta > worst.0 {
                    worst = (delta, Some(center.map(round)));
                }
            }
        }
    }
    worst
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let m = load(&args.document)?;
    let mut limb = BTreeSet::new();
    for name in m.parts.keys() {
        if ["arm_", "hand_", "leg_"]
            .iter()
            .any(|p| name.starts_with(p))
        {
            limb.extend(m.direct(name)?);
        }
    }
    let (front, back, mid) = profiles(&m, &limb);
    let row = band(&m, &limb);
    let result = json!({"side_front_kink":kink(&front),"side_back_kink":kink(&back),"front_midline_kink":kink(&mid),"side_front_bumps":bumps(&front,1.),"side_back_bumps":bumps(&back,-1.),"row_band":row});
    let ok = [front, back, mid].iter().all(|p| kink(p).0 < 12.)
        && result["side_front_bumps"]
            .as_array()
            .is_some_and(|a| a.len() <= 3)
        && row.0 < 20.;
    if args.json {
        println!("{result}");
    } else {
        for (name, v) in result.as_object().ok_or("invalid measurements")? {
            println!("{name} {v}");
        }
        println!("{}", if ok { "PASS" } else { "FAIL" });
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
