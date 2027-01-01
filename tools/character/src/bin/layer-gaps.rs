use clap::Parser;
use genos_character::{
    layer_gaps::{facing_hits, load, ray_hits, tris, vertex_normals, Mesh, Vertices},
    Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::json;
use std::{fs, path::PathBuf, process::ExitCode};
/// Measure normal gaps between clothing layers. Length inputs are metres.
#[derive(Parser)]
struct Options {
    /// Editable mesh JSON
    document: PathBuf,
    /// Inner part, or comma-separated mount parts with --seat
    inner: String,
    /// Outer part with children
    outer: String,
    /// Normal ray length
    #[arg(long, default_value_t = 0.05)]
    reach: f64,
    /// Minimum gap
    #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
    min: f64,
    /// Write `mesh_do` moves for nearby outer vertices
    #[arg(long, alias = "out")]
    fix: Option<PathBuf>,
    /// Extra displacement past minimum
    #[arg(long, default_value_t = 0.001)]
    margin: f64,
    /// Radius of cosine displacement falloff
    #[arg(long, default_value_t = 0.02)]
    radius: f64,
    /// Require the mount-facing patch to be within MAX
    #[arg(long, value_name = "MAX")]
    seat: Option<f64>,
    /// Print up to N shortest gaps
    #[arg(long, default_value_t = 5)]
    worst: usize,
}
struct Surface {
    verts: Vertices,
    pos: Vec<Vec3>,
    normals: Vec<Vec3>,
    triangles: Vec<[Vec3; 3]>,
}
impl Surface {
    fn new(mesh: &Mesh, names: &str) -> Result<Self> {
        let mut verts = Vertices::new();
        let mut faces = vec![];
        for name in names.split(',') {
            let (f, v) = mesh.part_faces(name)?;
            faces.extend(f);
            verts.extend(v);
        }
        let (sel, normals) = vertex_normals(&mesh.pos, &faces, &verts);
        Ok(Self {
            verts,
            pos: sel.iter().map(|&i| mesh.pos[i]).collect(),
            normals,
            triangles: tris(&faces)
                .into_iter()
                .map(|t| t.map(|i| mesh.pos[i]))
                .collect(),
        })
    }
}
fn percentile(sorted: &[f64], p: usize) -> f64 {
    let n = (sorted.len() - 1) * p;
    let t = (n % 100).to_f64().unwrap_or_default() / 100.;
    sorted[n / 100] * (1. - t) + sorted[n.div_ceil(100)] * t
}
fn seat(inner: &Surface, outer: &Surface, args: &Options, max: f64) -> bool {
    let reach = args.reach.max(0.1);
    let (dist, hit) = facing_hits(&outer.pos, &outer.normals, &inner.triangles, reach);
    let origins: Vec<_> = outer
        .pos
        .iter()
        .zip(&outer.normals)
        .map(|(&p, &n)| p + n * 1e-4)
        .collect();
    let (own, _) = ray_hits(&origins, &outer.normals, &outer.triangles, reach);
    let ids: Vec<_> = (0..dist.len())
        .filter(|&i| {
            dist[i].is_finite()
                && outer.normals[i].dot(hit[i]).abs() > 0.8
                && own[i] + 1e-4 >= dist[i]
        })
        .collect();
    let dir = ids
        .iter()
        .map(|&i| outer.normals[i])
        .sum::<Vec3>()
        .normalize_or_zero();
    let along: Vec<_> = outer.pos.iter().map(|p| p.dot(dir)).collect();
    let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
    let mut gaps: Vec<_> = ids
        .iter()
        .filter(|&&i| {
            outer.normals[i].dot(dir) > 25_f64.to_radians().cos()
                && along[i] >= hi - 0.3 * (hi - lo)
        })
        .map(|&i| dist[i] * 1000.)
        .collect();
    gaps.sort_by(f64::total_cmp);
    let Some(&largest) = gaps.last() else {
        println!(
            "{} on {}: seat FAIL, no mounting patch",
            args.outer, args.inner
        );
        return false;
    };
    let pass = largest <= max * 1000.;
    println!("{} on {}: seat {}, {} vertices face the mount, gap min {:.1} median {:.1} p95 {:.1} max {largest:.1} mm (limit {:.1})",args.outer,args.inner,if pass{"ok"}else{"FAIL"},gaps.len(),gaps[0],percentile(&gaps,50),percentile(&gaps,95),max*1000.);
    pass
}
fn gaps(inner: &Surface, outer: &Surface, reach: f64) -> Vec<(usize, f64)> {
    let (front, back) = ray_hits(&inner.pos, &inner.normals, &outer.triangles, reach);
    let through: Vec<_> = (0..front.len()).filter(|&i| back[i] < front[i]).collect();
    let mut gap = front;
    if !through.is_empty() {
        let origins: Vec<_> = through
            .iter()
            .map(|&i| inner.pos[i] - inner.normals[i] * 1e-4)
            .collect();
        let directions: Vec<_> = through.iter().map(|&i| -inner.normals[i]).collect();
        let (own, _) = ray_hits(&origins, &directions, &inner.triangles, reach);
        for (i, d) in through.into_iter().zip(own) {
            if d >= back[i] - 2e-4 {
                gap[i] = -back[i];
            }
        }
    }
    gap.into_iter()
        .enumerate()
        .filter(|(_, g)| g.is_finite())
        .collect()
}
fn fix(
    mesh: &Mesh,
    inner: &Surface,
    outer: &Surface,
    args: &Options,
    gaps: &[(usize, f64)],
) -> Result<()> {
    let Some(out) = &args.fix else {
        return Ok(());
    };
    let mut moves = vec![Vec3::ZERO; outer.pos.len()];
    for &(i, g) in gaps {
        if g >= args.min {
            continue;
        }
        let normal = inner.normals[i];
        let center = inner.pos[i] + normal * g.max(0.);
        for (delta, p) in moves.iter_mut().zip(&outer.pos) {
            let d = center.distance(*p);
            if d > args.radius {
                continue;
            }
            let weight = f64::midpoint(1., (std::f64::consts::PI * d / args.radius).cos());
            let push = normal * (args.min + args.margin - g) * weight;
            if push.length_squared() > delta.length_squared() {
                *delta = push;
            }
        }
    }
    let mut commands = vec![];
    for (&idx, d) in outer.verts.iter().zip(moves) {
        if d.length() > 1e-5 {
            commands.push(
                json!({"command":"select","mode":"vertex","by":"ids","vertices":[mesh.ids[idx]]}),
            );
            commands.push(
                json!({"command":"select_move","delta":d.map(|x|(x*1e6).round_ties_even()/1e6)}),
            );
        }
    }
    fs::write(out, serde_json::to_vec(&commands)?)?;
    println!("fix: {} outer vertices moved", commands.len() / 2);
    Ok(())
}
fn main() -> Result<ExitCode> {
    let args = Options::parse();
    if args.reach <= 0.
        || args.radius <= 0.
        || ![
            args.reach,
            args.radius,
            args.min,
            args.margin,
            args.seat.unwrap_or_default(),
        ]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err("invalid distance".into());
    }
    let mesh = load(&args.document)?;
    let inner = Surface::new(&mesh, &args.inner)?;
    let outer = Surface::new(&mesh, &args.outer)?;
    if let Some(max) = args.seat {
        return Ok(if seat(&inner, &outer, &args, max) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    if !inner.verts.is_disjoint(&outer.verts) {
        return Err("the parts share vertices".into());
    }
    let mut hits = gaps(&inner, &outer, args.reach);
    fix(&mesh, &inner, &outer, &args, &hits)?;
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mm: Vec<_> = hits.iter().map(|(_, g)| g * 1000.).collect();
    print!("{} under {}: ", args.inner, args.outer);
    if mm.is_empty() {
        println!("no covered vertex");
        return Ok(ExitCode::SUCCESS);
    }
    println!("covered {}, through {}, min gap {:.1} mm, p5 {:.1} mm, median {:.1} mm, under {:.1} mm: {}",mm.len(),mm.iter().filter(|v|**v<0.).count(),mm[0],percentile(&mm,5),percentile(&mm,50),args.min*1000.,hits.iter().filter(|(_,v)|*v<args.min).count());
    for &(i, g) in hits.iter().take(args.worst) {
        println!("{:6.1} mm at {:.3}", g * 1000., inner.pos[i]);
    }
    Ok(ExitCode::SUCCESS)
}
