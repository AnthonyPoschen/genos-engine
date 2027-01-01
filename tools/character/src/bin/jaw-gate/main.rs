mod section;
use clap::Parser;
use genos_character::{
    document,
    layer_gaps::{load, tris},
    Result, Vec3,
};
use glam::DVec2 as Point;
use num_traits::ToPrimitive;
use section::{arc, chains, corner, direction, ray, walk, Skin};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

#[derive(Parser)]
/// Measure the chin, jaw and neck after one subdivision. Exit 1 if any band fails.
struct Args {
    /// Native character document (.json or .gmesh).
    doc: PathBuf,
    /// Head template placement in metres.
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","1.535","0.0599"])]
    offset: Vec<f64>,
    /// Write profile.png to this directory.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Print only the measurements in JSON.
    #[arg(long)]
    json: bool,
}
fn prepare(args: &Args) -> Result<Skin> {
    let dir = tempfile::tempdir()?;
    let original = dir
        .path()
        .join("gate")
        .with_extension(args.doc.extension().ok_or("missing extension")?);
    fs::copy(&args.doc, &original)?;
    let file = dir.path().join("gate.json");
    let save = json!({"command":"save","path":file});
    if original != file {
        document::execute(&original, &save, None)?;
    }
    let mesh = load(&file)?;
    let names: Vec<String> = serde_json::from_str(include_str!("skin.json"))?;
    let (mut skin, mut other) = (BTreeSet::new(), BTreeSet::new());
    for (name, part) in mesh.parts {
        let set = if names.contains(&name) {
            &mut skin
        } else {
            &mut other
        };
        set.extend(serde_json::from_value::<Vec<u64>>(
            part["vertices"].clone(),
        )?);
    }
    let remove: Vec<_> = other.difference(&skin).collect();
    let mut cmds = vec![];
    if !remove.is_empty() {
        cmds.push(json!({"command":"select","by":"ids","vertices":remove}));
        cmds.push(json!({"command":"select_delete"}));
    }
    cmds.push(json!({"command":"subdivide","levels":1}));
    cmds.push(save);
    document::batch(&original, &cmds, None)?;
    let mesh = load(&file)?;
    let off = Vec3::from_slice(&args.offset);
    let vertices: Vec<_> = mesh.pos.into_iter().map(|v| v - off).collect();
    let triangles = tris(&mesh.faces)
        .into_iter()
        .map(|face| face.map(|i| vertices[i]))
        .filter(|t| t.iter().all(|p| p.y > -0.16 && p.y < 0.12))
        .collect();
    Ok(Skin {
        vertices,
        triangles,
    })
}
#[derive(Default)]
struct Report {
    values: BTreeMap<String, f64>,
    plots: Vec<(&'static str, Vec<Point>)>,
    marks: Vec<(&'static str, Point)>,
    notes: Vec<String>,
}
impl Report {
    fn record(&mut self, key: &str, value: f64) {
        self.values.insert(key.into(), value);
    }
    fn midline(&mut self, skin: &Skin) -> Result<(Point, Point)> {
        let lines = skin.slice(0.0003 * Vec3::X, Vec3::X, |p| Point::new(p.z, p.y));
        let path = walk(&lines, |p| p.y > 0.045 && p.y < 0.07, 0.2)?;
        let dist = arc(&path);
        let lip = path[0];
        let peak = (0..path.len())
            .filter(|&i| path[i].y < lip.y - 0.01 && path[i].y > lip.y - 0.045)
            .max_by(|&a, &b| path[a].x.total_cmp(&path[b].x))
            .ok_or("no chin")?;
        let score = |i: usize| path[i].x - path[i].y;
        let tip = (peak + 1..path.len())
            .filter(|&i| dist[i] < dist[peak] + 0.05)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .ok_or("missing chin tip")?;
        let (bend, _) = corner(&path, dist[tip] + 0.010, dist[tip] + 0.070, 0.012, 1.)?;
        let (chin, neck) = (path[tip], path[bend]);
        let range =
            |lo, hi| &path[dist.partition_point(|&d| d < lo)..dist.partition_point(|&d| d <= hi)];
        let under = range(dist[tip] + 0.003, dist[bend] - 0.004);
        let throat = range(dist[bend] + 0.005, dist[bend] + 0.030);
        if under.len() >= 3 && throat.len() >= 3 {
            let chord = neck - chin;
            let angle = direction(under, -chord)
                .angle_to(direction(throat, throat[throat.len() - 1] - neck));
            self.record("cervicomental_angle", angle.abs().to_degrees());
            let bulge = |p: Point| chord.perp_dot(p - chin) / chord.length() * 1000.;
            let fullness = path[tip..=bend]
                .iter()
                .copied()
                .filter(|&p| {
                    (0.25..=0.9).contains(&((p - chin).dot(chord) / chord.length_squared()))
                })
                .map(bulge)
                .fold(0., f64::max);
            self.record("submental_fullness", fullness);
            self.record("submental_length", chord.length() * 1000.);
            self.record("submental_drop", -chord.y * 1000.);
            let offsets = path[tip..=bend]
                .iter()
                .step_by(3)
                .map(|&p| format!("{:.0},{:.0}({:+.1})", p.x * 1000., p.y * 1000., bulge(p)))
                .collect::<Vec<_>>();
            self.notes.push(format!(
                "submental (z,y mm, out of chord) {}",
                offsets.join(" ")
            ));
        }
        self.record("chin_height_li_gn", (lip.y - chin.y) * 1000.);
        self.marks = vec![("li", lip), ("pg", path[peak]), ("gn", chin), ("c", neck)];
        self.notes.push(format!(
            "midline (z,y mm) {}",
            self.marks
                .iter()
                .map(|(name, p)| format!("{name} {:.1},{:.1}", p.x * 1000., p.y * 1000.))
                .collect::<Vec<_>>()
                .join("  ")
        ));
        self.plots.push(("midline", path));
        Ok((chin, neck))
    }
    fn jaw(&mut self, skin: &Skin, chin: Point) -> Result<()> {
        let origin = Vec3::Z * -0.03;
        for (name, degrees, label) in [
            ("mid", 35_f64, "mid (35 deg)"),
            ("gonial", 62., "gonial (62 deg)"),
        ] {
            let (sine, cosine) = degrees.to_radians().sin_cos();
            let axis = Vec3::new(sine, 0., cosine);
            let mut lines = skin.slice(origin, axis.cross(Vec3::Y), |p| {
                Point::new((p - origin).dot(axis), p.y)
            });
            lines.retain(|pair| pair.iter().all(|p| p.x > 0.));
            let path = walk(&lines, |p| (p.y - chin.y - 0.06).abs() < 0.003, 0.16)?;
            let radii = (-2..=6)
                .rev()
                .map(|i| {
                    let distance = |p: Point| (p.y - chin.y - f64::from(i) * 0.01).abs();
                    let radius = path
                        .iter()
                        .min_by(|a, b| distance(**a).total_cmp(&distance(**b)))
                        .map_or(0., |p| p.x * 1000.);
                    format!("{:+}:{radius:.0}", 10 * i)
                })
                .collect::<Vec<_>>();
            self.notes.push(format!(
                "section {name} r by height over gn (mm) {}",
                radii.join(" ")
            ));
            let lengths = arc(&path);
            let zone = |p: &Point| p.y > chin.y - 0.010 && p.y < chin.y + 0.055;
            let lo = path.iter().position(zone).ok_or("missing jaw section")?;
            let hi = path.iter().rposition(zone).ok_or("missing jaw section")?;
            if let Ok((index, turn)) = corner(&path, lengths[lo], lengths[hi], 0.010, -1.) {
                let p = path[index];
                let point = origin + p.x * axis + p.y * Vec3::Y;
                self.record(&format!("jaw_border_turn_{name}"), turn);
                self.record(&format!("jaw_border_height_{name}"), (p.y - chin.y) * 1000.);
                let [x, y, z] = (point * 1000.).to_array();
                self.notes.push(format!("jaw border {name} ({degrees:.0} deg) turn {turn:.1} deg at x {x:.1} y {y:.1} z {z:.1}"));
                if name == "gonial" && turn >= 10. {
                    self.record(
                        "mandibular_plane_angle",
                        (p.y - chin.y)
                            .atan2(point.x.hypot(point.z - chin.x))
                            .to_degrees(),
                    );
                }
            }
            self.plots.push((label, path));
        }
        Ok(())
    }
    fn neck(&mut self, skin: &Skin, chin: Point, neck: Point) {
        let (sine, cosine) = 15_f64.to_radians().sin_cos();
        let normal = Vec3::new(0., cosine, sine);
        let origin = Vec3::new(0., -0.025, 0.05);
        let sections = skin.slice(origin, normal, |p| {
            Point::new(p.x, normal.cross(Vec3::X).dot(p - origin))
        });
        let mut shortest = f64::INFINITY;
        let mut ring = vec![];
        for line in chains(&sections) {
            let close = line[0].distance(line[line.len() - 1]);
            let length = arc(&line)[line.len() - 1] + close;
            let center =
                line.iter().map(|p| p.x).sum::<f64>() / line.len().to_f64().unwrap_or_default();
            if line.len() >= 10 && close < 0.01 && center.abs() < 0.02 && length < shortest {
                shortest = length;
                ring = line;
            }
        }
        let width = |xs: Vec<f64>| {
            (xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - xs.iter().copied().fold(f64::INFINITY, f64::min))
                * 1000.
        };
        if !ring.is_empty() {
            self.record("neck_circumference", shortest * 1000.);
            self.record("neck_breadth", width(ring.iter().map(|p| p.x).collect()));
            self.plots.push(("neck ring", ring));
        }
        let jaw = width(
            skin.vertices
                .iter()
                .filter(|p| (p.y - chin.y - 0.03).abs() < 0.004 && p.z > -0.02 && p.z < 0.015)
                .map(|p| p.x)
                .collect(),
        );
        if jaw > 0. {
            self.record("bigonial_breadth", jaw);
            if let Some(&value) = self.values.get("neck_breadth") {
                self.record("neck_to_jaw_width", value / jaw);
            }
        }
        let lines = skin.slice(Vec3::Y * (neck.y - 0.07), Vec3::Y, |p| Point::new(p.x, p.z));
        let front: Vec<_> = (60..=300)
            .filter_map(|k| ray(&lines, f64::from(k) / 2.))
            .collect();
        let peak = |sign: f64| {
            front
                .iter()
                .filter(|p| p.x * sign > 0.01)
                .map(|p| p.y)
                .max_by(f64::total_cmp)
        };
        let center = front.iter().min_by(|a, b| a.x.abs().total_cmp(&b.x.abs()));
        if let (Some(left), Some(right), Some(mid)) = (peak(1.), peak(-1.), center) {
            self.record(
                "scm_front_hollow",
                (f64::midpoint(left, right) - mid.y) * 1000.,
            );
        }
    }
    fn draw(&self, out: &Path) -> Result<()> {
        fs::create_dir_all(out)?;
        let font = String::from_utf8(
            Command::new("fc-match")
                .args(["-f", "%{file}", "sans"])
                .output()?
                .stdout,
        )?;
        let mut cmd = Command::new("magick");
        cmd.args([
            "-size",
            "768x400",
            "xc:#fafafa",
            "-font",
            font.trim(),
            "-pointsize",
            "11",
        ]);
        for (i, (label, line)) in self.plots.iter().enumerate() {
            let left = i * 192;
            let min = line
                .iter()
                .copied()
                .reduce(Point::min)
                .ok_or("empty plot")?;
            let max = line
                .iter()
                .copied()
                .reduce(Point::max)
                .ok_or("empty plot")?;
            let offset = Point::new(left.to_f64().ok_or("plot")? + 96., 211.);
            let scale = 2500_f64
                .min(172. / (max.x - min.x))
                .min(345. / (max.y - min.y));
            let project = |p: Point| offset + (p - min.midpoint(max)) * Point::new(scale, -scale);
            let path = line
                .iter()
                .map(|&p| {
                    let point = project(p);
                    format!("{:.2},{:.2}", point.x, point.y)
                })
                .collect::<Vec<_>>()
                .join(" ");
            cmd.args([
                "-stroke",
                "none",
                "-fill",
                "black",
                "-annotate",
                &format!("+{}+15", left + 4),
                label,
                "-fill",
                "none",
                "-stroke",
                "#2828a0",
                "-strokewidth",
                "2",
                "-draw",
                &format!("polyline {path}"),
            ]);
            if i == 0 {
                for (name, p) in &self.marks {
                    let pos = project(*p);
                    let (x, y) = (pos.x, pos.y);
                    cmd.args([
                        "-stroke",
                        "none",
                        "-fill",
                        "#c81e1e",
                        "-draw",
                        &format!(
                            "circle {x},{y} {},{y} text {},{} '{name}'",
                            x + 3.,
                            x + 5.,
                            y + 5.
                        ),
                    ]);
                }
            }
        }
        if !cmd.arg(out.join("profile.png")).status()?.success() {
            return Err("profile drawing failed".into());
        }
        Ok(())
    }
    fn judge(&self, machine: bool) -> Result<ExitCode> {
        type Band = (String, Option<f64>, Option<f64>, String);
        let bands: Vec<Band> = serde_json::from_str(include_str!("bands.json"))?;
        let mut fails = 0;
        let limit = |limit: Option<f64>| limit.map_or(String::new(), |v| format!("{v:?}"));
        for (key, lo, hi, source) in &bands {
            let value = self.values.get(key);
            let pass =
                value.is_some_and(|&v| lo.is_none_or(|l| v >= l) && hi.is_none_or(|h| v <= h));
            if !pass {
                fails += 1;
            }
            if !machine {
                let status = if pass { "pass" } else { "FAIL" };
                let number = value.map_or_else(|| "missing".into(), |v| format!("{v:.2}"));
                println!(
                    "{key:24} {number:>8}  [{:>6} .. {:<6}]  {status}  {source}",
                    limit(*lo),
                    limit(*hi)
                );
            }
        }
        if machine {
            let rounded: BTreeMap<_, _> = self
                .values
                .iter()
                .map(|(k, v)| (k, (v * 1000.).round() / 1000.))
                .collect();
            println!("{}", serde_json::to_string(&rounded)?);
        } else {
            for (key, value) in &self.values {
                if !bands.iter().any(|e| e.0 == *key) {
                    println!("{key:24} {value:8.2}  (not gated)");
                }
            }
            for line in &self.notes {
                println!("note {line}");
            }
            println!("{fails} of {} checks fail", bands.len());
        }
        Ok(if fails == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let skin = prepare(&args)?;
    let mut report = Report::default();
    let (chin, neck) = report.midline(&skin)?;
    report.jaw(&skin, chin)?;
    report.neck(&skin, chin, neck);
    if let Some(path) = args.out {
        report.draw(&path)?;
    }
    report.judge(args.json)
}
