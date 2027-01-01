mod draw;
mod grid;
mod outline;
mod wall;
use clap::Parser;
use genos_character::{
    geometry::mean,
    layer_gaps::{load, Mesh},
    Result, Vec3,
};
use glam::DVec2 as Point;
use grid::Grid;
use num_traits::ToPrimitive;
use outline::Outline;
use std::{path::PathBuf, process::ExitCode};
const PX: f64 = 0.00025;
#[derive(Parser)]
/// Compare the left ear's shape and relief to the lateral tracing and check lid clearance.
struct Args {
    /// Native document in JSON.
    doc: PathBuf,
    /// Template translation on the body, in metres.
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","0","0"])]
    offset: Vec<f64>,
    /// Template scale before translation.
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["1","1","1"])]
    scale: Vec<f64>,
    /// Save a 768 by 384 pixel relief and section overlay.
    #[arg(long)]
    png: Option<PathBuf>,
    /// Print sectors, rear profiles, seam samples and outline areas.
    #[arg(long)]
    debug: bool,
}
fn number(i: usize) -> f64 {
    i.to_f64().unwrap_or_default()
}
fn index(x: f64) -> usize {
    x.to_usize().unwrap_or_default()
}
fn median(mut values: Vec<f64>) -> f64 {
    values.retain(|x| x.is_finite());
    values.sort_by(f64::total_cmp);
    if values.is_empty() {
        return f64::NAN;
    }
    f64::midpoint(values[values.len() / 2], values[(values.len() - 1) / 2])
}
fn part(mesh: &Mesh, name: &str) -> Result<Vec<bool>> {
    let mut mask = vec![false; mesh.pos.len()];
    if let Some(data) = mesh.parts.get(name) {
        for i in serde_json::from_value::<Vec<u64>>(data["vertices"].clone())? {
            if let Some(&id) = mesh.index.get(&i) {
                mask[id] = true;
            }
        }
    }
    Ok(mask)
}
#[derive(Default)]
struct Checks {
    count: usize,
    passed: usize,
}
impl Checks {
    fn check(&mut self, name: &str, value: f64, pass: bool, unit: &str) {
        let ok = value.is_finite() && pass;
        self.passed += usize::from(ok);
        self.count += 1;
        let state = if ok { "PASS" } else { "FAIL" };
        println!("{state}  {name:28} {value:8.2} {unit}");
    }
    fn min(&mut self, name: &str, value: f64, limit: f64) {
        self.check(name, value, value >= limit, "mm");
    }
    fn max(&mut self, name: &str, value: f64, limit: f64) {
        self.check(name, value, value <= limit, "mm");
    }
    fn lid(&mut self, mesh: &Mesh) -> Result<()> {
        let points = |mask: &[bool]| {
            mesh.pos
                .iter()
                .copied()
                .enumerate()
                .filter(|(i, _)| mask[*i])
                .map(|(_, p)| p)
                .collect::<Vec<_>>()
        };
        let ball = points(&part(mesh, "eyeball_l")?);
        let mask = part(mesh, "eye_l_margin")?;
        let margin = points(&mask);
        if ball.is_empty() || margin.is_empty() {
            return Ok(());
        }
        let center = mean(&ball);
        let radius = median(ball.iter().map(|p| p.distance(center)).collect());
        let over = margin
            .iter()
            .filter(|p| p.truncate().distance(center.truncate()) <= radius - 0.0005);
        let gap = |p: &Vec3| (p.distance(center) - radius) * 1000.;
        self.max(
            "lower lid gap (max)",
            over.clone()
                .filter(|p| p.y < center.y)
                .map(gap)
                .fold(f64::NEG_INFINITY, f64::max),
            0.5,
        );
        self.max(
            "lid margin gap (max)",
            over.map(gap).fold(f64::NEG_INFINITY, f64::max),
            0.5,
        );
        let mut opening: Vec<_> = margin.iter().map(|p| p.truncate()).collect();
        outline::around(&mut opening, center.truncate());
        let mut rim = part(mesh, "eye_l_rim")?;
        for (v, m) in rim.iter_mut().zip(mask) {
            *v &= !m;
        }
        let clear = points(&rim)
            .iter()
            .filter(|p| {
                p.truncate().distance(center.truncate()) < radius
                    && p.z > center.z
                    && !outline::inside(&opening, p.truncate())
            })
            .map(gap)
            .fold(f64::INFINITY, f64::min);
        self.min("lid skin over the eyeball (min)", clear, 0.05);
        Ok(())
    }
    fn rim(&mut self, grid: &Grid, shape: &Outline, relief: &[f64], debug: bool) {
        let mut sectors = [f64::NEG_INFINITY; 14];
        let (mut outer, mut inner) = (vec![], vec![]);
        let border: Vec<_> = (0..grid.mask.len())
            .filter(|&i| {
                !grid.mask[i]
                    && [i + 1, i.wrapping_sub(1), i + grid.w, i.wrapping_sub(grid.w)]
                        .iter()
                        .any(|&k| grid.mask.get(k) == Some(&true))
            })
            .map(|i| grid.pos(i))
            .collect();
        for (i, &height) in relief.iter().enumerate() {
            if !height.is_finite() {
                continue;
            }
            let p = grid.pos(i);
            let dist = border
                .iter()
                .map(|q| q.distance_squared(p))
                .fold(f64::INFINITY, f64::min)
                .sqrt()
                * 64.
                / shape.frame.length;
            let local = shape.frame.local(p);
            if dist > 0.8 && dist < 3. {
                let angle = local.y.atan2(local.x).to_degrees();
                if local.y > -0.05 && local.x < 0.12 && angle >= 60. {
                    let bin = index((angle - 60.) / 10.);
                    sectors[bin] = sectors[bin].max(height);
                }
                if local.y < -0.36 {
                    outer.push(height);
                }
            } else if dist > 3.5 && dist < 6. && local.y < -0.36 {
                inner.push(height);
            }
        }
        if debug {
            println!("rim sectors {sectors:.2?}");
        }
        let fraction = number(sectors.iter().filter(|&&x| x > 0.35).count())
            / number(sectors.iter().filter(|x| x.is_finite()).count().max(1));
        self.check(
            "helix rim top and back",
            fraction,
            fraction >= 0.85,
            "share of sectors",
        );
        self.max(
            "lobe rimless (edge - inside)",
            median(outer) - median(inner),
            0.2,
        );
    }
    fn features(&mut self, grid: &Grid, shape: &Outline, rel: &[f64], bp: &[f64]) {
        let center = |name: &str| (shape.marks[name] - grid.lo) / PX;
        let at = |name: &str, radius: f64, sign: f64, image: &[f64]| {
            let q = center(name);
            let limit = (radius * shape.frame.length / (64. * PX)).powi(2);
            sign * image
                .iter()
                .enumerate()
                .filter(|(i, x)| x.is_finite() && grid.xy(*i).distance_squared(q) <= limit)
                .map(|(_, v)| sign * v)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        self.max("scapha groove", at("scapha", 2.5, -1., bp), -0.35);
        self.min(
            "antihelix ridge",
            at("antihelix", 2.5, 1., bp).min(at("antihelix_low", 2.5, 1., bp)),
            0.35,
        );
        self.min("superior crus ridge", at("superior_crus", 2.5, 1., bp), 0.3);
        self.min("inferior crus ridge", at("inferior_crus", 2.5, 1., bp), 0.3);
        self.max("fossa triangularis groove", at("fossa", 2.5, -1., bp), -0.3);
        let peak = |name| at(name, 2.5, 1., rel);
        let crus = peak("helix_crus");
        let cavum = at("cavum", 3., -1., rel);
        self.min(
            "helix crus over cymba",
            crus - at("cymba", 2.5, -1., rel),
            1.5,
        );
        self.min("helix crus over cavum", crus - cavum, 2.);
        self.min(
            "concha depth (antihelix-cavum)",
            at("antihelix", 3., 1., rel).max(at("antihelix_low", 3., 1., rel)) - cavum,
            7.,
        );
        let floor = grid.components(rel.iter().map(|&v| v <= cavum + 2.5).collect());
        let near = center("cavum").floor();
        let count = floor
            .iter()
            .filter(|group| {
                group
                    .iter()
                    .any(|&i| (grid.xy(i) - near).abs().max_element() <= 12.)
            })
            .map(Vec::len)
            .sum();
        let area = number(count) * (PX * 64. / shape.frame.length).powi(2);
        self.check("concha floor area", area, area >= 50., "mm2");
        let tragus = peak("tragus");
        let other = peak("antitragus");
        self.min("tragus over cavum", tragus - cavum, 4.);
        self.min("antitragus over cavum", other - cavum, 3.);
        self.min(
            "incisura anterior (open front)",
            tragus.min(crus) - at("incisura_anterior", 2., -1., rel),
            1.5,
        );
        self.min(
            "intertragic notch",
            tragus.min(other) - at("intertragic_notch", 2., -1., rel),
            1.5,
        );
    }
    fn seam(&mut self, grid: &Grid, shape: &Outline, debug: bool) {
        let mut turn = 0_f64;
        let mut seam = 0_f64;
        let kernel = grid::weights(2);
        let start = index((shape.marks["tragus"].y - grid.lo.y) / PX);
        let end = index((shape.marks["helix_crus"].y + shape.frame.length / 16. - grid.lo.y) / PX);
        for row in (start..=end.min(grid.h - 1)).step_by(4) {
            let Some(col) = (0..grid.w).rev().find(|&i| shape.mask[row * grid.w + i]) else {
                continue;
            };
            if col < 16 || col + 32 >= grid.w {
                continue;
            }
            let base = row * grid.w + col - 16;
            let heights: Vec<_> = (4..=16).map(|j| grid.height[base + 2 * j]).collect();
            if heights.iter().all(|x| x.is_finite()) {
                for j in 0..heights.len() {
                    let high = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    turn = turn
                        .max(1000. * (high(&heights[..=j]).min(high(&heights[j..])) - heights[j]));
                }
            }
            let curve: Vec<_> = (0..25).map(|j| grid.curve[base + 2 * j]).collect();
            if curve.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let mut ripple = 0_f64;
            for j in 4..=16 {
                let smooth = kernel
                    .iter()
                    .enumerate()
                    .map(|(k, w)| curve[(k + j).saturating_sub(8).min(24)] * w)
                    .sum::<f64>();
                ripple = ripple.max((curve[j] - smooth).abs() / grid.range);
            }
            if debug {
                println!(
                    "seam {:?} ripple {ripple:.2} curvature {curve:.1?} heights {heights:.5?}",
                    grid.pos(base + 16)
                );
            }
            seam = seam.max(ripple);
        }
        self.max("front root: no groove round it", turn, 0.15);
        self.check(
            "front seam: no ripple at edge",
            seam,
            seam <= 0.8,
            "of range",
        );
    }
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let mut mesh = load(&args.doc)?;
    let scale = Vec3::from_slice(&args.scale);
    if scale.abs().min_element() <= 0. {
        return Err("zero scale".into());
    }
    for p in &mut mesh.pos {
        *p = (*p - Vec3::from_slice(&args.offset)) / scale;
    }
    let ear = part(&mesh, "ear_l")?;
    let head = if mesh.parts.contains_key("head") {
        part(&mesh, "head")?
    } else {
        vec![true; mesh.pos.len()]
    };
    let grid = Grid::build(&mesh, &ear, &head)?;
    let shape = Outline::fit(&grid, args.debug)?;
    let mut report = Checks::default();
    report.check("outline IoU", shape.iou, shape.iou >= 0.90, "");
    report.max("outline mean distance", shape.distance, 1.2);
    let (rel, bp) = grid.relief();
    report.rim(&grid, &shape, &bp, args.debug);
    report.features(&grid, &shape, &rel, &bp);
    report.seam(&grid, &shape, args.debug);
    let sections = wall::measure(&mesh, &ear, &shape, args.debug, &mut report);
    report.lid(&mesh)?;
    let ok = report.count == report.passed;
    let status = if ok { "PASS" } else { "FAIL" };
    println!(
        "{status}  ear gate: {} of {} checks pass",
        report.passed, report.count
    );
    if let Some(path) = args.png {
        draw::overlay(&grid, &shape, &bp, &sections, &path)?;
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
