use genos_lighting_tools::{
    driver::{finish, list, num, view, Config, Driver, Grades},
    frame::Frame,
    image, mean, number,
    voxels::point,
    Result,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};
const HELP: &str = include_str!("../../help/cone_stability_gate.txt");
struct Scene {
    driver: Driver,
    position: [f64; 3],
    yaw: f64,
    pitch: f64,
}
fn difference(a: &Path, b: &Path) -> Result<[usize; 4]> {
    let old = image(a)?;
    let new = image(b)?;
    if (old.width, old.height) != (new.width, new.height) {
        return Err("capture size changed".into());
    }
    let mut counts = [0; 4];
    for (p, q) in old
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(new.pixels.as_chunks::<4>().0)
    {
        let change = p[0]
            .abs_diff(q[0])
            .max(p[1].abs_diff(q[1]))
            .max(p[2].abs_diff(q[2]));
        counts[0] += usize::from(change > 0);
        counts[1] += usize::from(change > 1);
        counts[2] += usize::from(change > 2);
        counts[3] += 1;
    }
    Ok(counts)
}
fn grey(path: &Path) -> Result<Frame> {
    Frame::load(path, |p| {
        (0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])).round()
    })
}
fn pops(frames: &VecDeque<Vec<Frame>>) -> Result<usize> {
    let (prev, cur, next) = (&frames[0], &frames[1], &frames[2]);
    if frames.iter().flatten().any(|f| f.size() != cur[0].size()) {
        return Err("capture size changed".into());
    }
    Ok((0..cur[0].v.len())
        .filter(|&i| {
            let second = (prev[0].v[i] + next[0].v[i] - 2. * cur[0].v[i]).abs();
            second > 6.
                && (1..4).all(|j| {
                    (cur[j].v[i] - prev[j].v[i]).abs() <= 2.
                        && (next[j].v[i] - cur[j].v[i]).abs() <= 2.
                })
        })
        .count())
}
impl Scene {
    fn pose(&self, yaw_delta: f64, side: f64, forward: f64, frames: u32) -> Result {
        let [x, y, z] = self.position;
        let (yaw_sin, cosine) = self.yaw.sin_cos();
        self.driver.call("camera",json!({"position":[x+side*cosine+forward*yaw_sin,y,z+side*yaw_sin-forward*cosine],"yaw":self.yaw+yaw_delta,"pitch":self.pitch}))?;
        self.driver.wait(frames)
    }
    fn shot(&self, name: &str, mode: &str) -> Result<PathBuf> {
        let mut ask = json!({"path":format!("{name}.png")});
        if !mode.is_empty() {
            ask["mode"] = json!(mode);
        }
        let r = self.driver.call("capture", ask)?;
        Ok(self
            .driver
            .out
            .join(r["path"].as_str().ok_or("missing capture path")?))
    }
    fn turn(&self, label: &str) -> Result<[usize; 5]> {
        self.pose(0., 0., 0., 120)?;
        self.driver.settle(1.5)?;
        let before = self.shot(&format!("d-{label}-before"), "")?;
        let albedo = self.shot(&format!("d-{label}-albedo-before"), "albedo")?;
        self.pose(std::f64::consts::FRAC_PI_6, 0., 0., 20)?;
        self.driver.settle(1.5)?;
        self.pose(0., 0., 0., 60)?;
        self.driver.settle(1.5)?;
        let after = self.shot(&format!("d-{label}-after"), "")?;
        let other = self.shot(&format!("d-{label}-albedo-after"), "albedo")?;
        let [changed, far, very, total] = difference(&before, &after)?;
        Ok([changed, far, very, total, difference(&albedo, &other)?[0]])
    }
    fn moving(&self, label: &str, steps: u32) -> Result<(f64, f64)> {
        let d = &self.driver;
        let lights = d.get("lights")?;
        let suns: Vec<_> = list(&lights)?
            .iter()
            .enumerate()
            .filter_map(|(i, v)| (v["directional"] == true && v["on"] != false).then_some(i))
            .collect();
        for i in &suns {
            d.call("light", json!({"index":i,"on":false}))?;
        }
        d.settle(1.5)?;
        let mut frames = VecDeque::new();
        let mut counts = vec![];
        for i in 0..steps {
            self.pose(0., 0.01 * f64::from(i), 0., 3)?;
            let mut captures = vec![];
            for mode in ["full", "depth", "albedo", "normal"] {
                captures.push(grey(
                    &self.shot(&format!("f-{label}-{i:03}-{mode}"), mode)?,
                )?);
            }
            frames.push_back(captures);
            if frames.len() == 3 {
                counts.push(number(pops(&frames)?));
                frames.pop_front();
            }
        }
        for i in suns {
            d.call("light", json!({"index":i,"on":true}))?;
        }
        self.pose(0., 0., 0., 30)?;
        Ok((mean(&counts), counts.into_iter().fold(0., f64::max)))
    }
    fn seats(&self, g: &mut Grades) -> Result {
        let cells = || -> Result<BTreeMap<String, [f64; 3]>> {
            let response = self.driver.call("cone_probes", json!({"cascade":0}))?;
            list(&response["probes"])?
                .iter()
                .map(|p| {
                    Ok((
                        format!(
                            "{}:{}:{}",
                            p["lod"],
                            p["face"].as_u64().unwrap_or(0),
                            p["cell"]
                        ),
                        point(&p["seat"])?,
                    ))
                })
                .collect()
        };
        let base = cells()?;
        self.pose(5f64.to_radians(), 0., 0., 20)?;
        let turned = cells()?;
        self.pose(0., 0., 0., 20)?;
        self.pose(0., 0.1, 0., 20)?;
        let stepped = cells()?;
        self.driver.save(
            "seats.json",
            &json!({"base":base.len(),"turned":turned.len(),"stepped":stepped.len()}),
        )?;
        for (name, other) in [("5 degree yaw", turned), ("10 cm step", stepped)] {
            let (mut shared, mut moved, mut worst) = (0, 0, 0f64);
            for (k, p) in &base {
                if let Some(q) = other.get(k) {
                    let distance = p
                        .iter()
                        .zip(q)
                        .map(|(x, y)| (x - y).powi(2))
                        .sum::<f64>()
                        .sqrt();
                    shared += 1;
                    moved += usize::from(distance > 0.001);
                    worst = worst.max(distance);
                }
            }
            g.grade(
                "C seats",
                shared > 0 && moved == 0,
                &format!(
                    "{name}: {moved} of {shared} moved over 1 mm, worst {:.1} mm",
                    1000. * worst
                ),
            );
        }
        self.pose(0., 0., 0., 20)
    }
    fn lamp(&self, g: &mut Grades) -> Result {
        let driver = &self.driver;
        let Some(index) = list(&driver.get("lights")?)?
            .iter()
            .position(|v| v["directional"] != true)
        else {
            g.grade("E lamp", false, "no point lamp");
            return Ok(());
        };
        driver.wait(60)?;
        let [x, y, z] = point(&driver.get("lights")?[index]["position"])?;
        let still = self.shot("e-before", "")?;
        driver.call("light", json!({"index":index,"position":[x+0.5,y,z]}))?;
        driver.wait(1)?;
        let first = self.shot("e-first", "")?;
        driver.settle(1.)?;
        let later = self.shot("e-later", "")?;
        let base = grey(&still)?;
        let diff =
            |path: &Path| -> Result<f64> { Ok(grey(path)?.diff(&base, true).v.iter().sum()) };
        let total = diff(&later)?;
        let share = if total > 0. {
            diff(&first)? / total
        } else {
            0.
        };
        let moved = difference(&still, &later)?[1];
        let dropped = driver.get("cone_stats")?["lamp_dropped"]
            .as_u64()
            .unwrap_or(0);
        g.grade(
            "E lamp follows in one frame",
            moved > 0 && share >= 0.5 && dropped == 0,
            &format!("{moved} pixels, first frame share {share:.3}, dropped {dropped}"),
        );
        Ok(())
    }
    fn rebuild(&self, g: &mut Grades) -> Result {
        let d = &self.driver;
        self.pose(0., 0., 0., 30)?;
        let before = d.get("cone_stats")?["field"].clone();
        let mut lum = vec![];
        for i in 0..41 {
            self.pose(0., 0., f64::from(i) * 0.1, 1)?;
            lum.push(num(&d.get("luminance")?, "luminance")?);
        }
        d.wait(60)?;
        let changed = before != d.get("cone_stats")?["field"];
        let dips: Vec<_> = lum
            .windows(3)
            .enumerate()
            .filter_map(|(i, v)| (v[1] < 0.4 * (v[0] + v[2])).then_some(i + 1))
            .collect();
        d.save("g-luminance.json", &json!(lum))?;
        g.grade(
            "G clip rebuild",
            changed && dips.is_empty(),
            &format!("rebuilt {changed}, frames under 80% of neighbours {dips:?}"),
        );
        self.pose(0., 0., 0., 20)
    }
}
fn no_drops(stats: &Value, g: &mut Grades) -> Result {
    let mut ok = true;
    for v in list(stats)? {
        ok &= num(v, "dropped_compact")? == 0. && num(v, "dropped_insert")? == 0.;
    }
    g.grade("B nothing dropped", ok, &stats.to_string());
    Ok(())
}
fn config() -> Result<Config> {
    Config::parse(
        HELP,
        18797,
        "",
        &[
            ("view", "hall"),
            ("size", "1280x720"),
            ("only", "A,B,C,D,E,F,G"),
            ("flicker-margin", "0.002"),
            ("steps", "30"),
            ("pop-ratio", "2.5"),
            ("fog", "off"),
            ("reflections", "on"),
        ],
    )
}
fn run() -> Result<bool> {
    let cfg = config()?;
    let (name, cam, out) = view(&cfg, "cone-stability")?;
    let scene = Scene {
        driver: Driver::start(&cfg, &out, name, &[], true, 300)?,
        position: point(&cam["position"])?,
        yaw: num(&cam, "yaw")?,
        pitch: num(&cam, "pitch")?,
    };
    let d = &scene.driver;
    let mut grades = Grades::default();
    println!("{} {}", &cfg["view"], &cfg["size"]);
    d.call("time", json!({"pause":true}))?;
    for (k, cmd) in [
        ("fog", "set_fog_settings"),
        ("reflections", "set_reflection_settings"),
    ] {
        if &cfg[k] == "off" {
            d.call(cmd, json!({"enabled":"off"}))?;
        }
    }
    scene.pose(0., 0., 0., 60)?;
    if ["D", "E", "F"].iter().any(|k| cfg.only(k)) {
        let ev = d.get("get_hdr")?["ev100"].to_string();
        d.call(
            "set_hdr_settings",
            json!({"exposure_mode":"fixed","ev100":ev}),
        )?;
    }
    let steps = cfg["steps"].parse()?;
    let old_turn = cfg.only("D").then(|| scene.turn("old")).transpose()?;
    let old_pops = cfg
        .only("F")
        .then(|| scene.moving("old", steps))
        .transpose()?;
    let flicker = |label: &str| {
        num(
            &d.call(
                "flicker",
                json!({"frames":60,"heatmap":format!("{label}-flicker.png")}),
            )?,
            "popped_share",
        )
    };
    let old = if cfg.only("A") {
        d.call("wait_settled", json!({"timeout_frames":900}))?;
        Some(flicker("old")?)
    } else {
        None
    };
    d.call("lighting.set_settings", json!({"cone_cascades":"on"}))?;
    d.ready(true)?;
    d.wait(5)?;
    scene.pose(0., 0., 0., 30)?;
    let stats = &d.get("cone_stats")?["cascades"];
    d.save("cone-stats.json", stats)?;
    if let Some(before) = old {
        let now = flicker("cone")?;
        let limit = before + cfg.num("flicker-margin")?;
        grades.grade(
            "A still camera",
            now <= limit,
            &format!("cone {now:.4}, old {before:.4}, limit {limit:.4}"),
        );
    }
    if cfg.only("B") {
        no_drops(stats, &mut grades)?;
    }
    if cfg.only("C") {
        scene.seats(&mut grades)?;
    }
    if let Some([before, ..]) = old_turn {
        let [changed, far, very, total, albedo] = scene.turn("cone")?;
        grades.grade("D return to pose",very==0&&far*10_000<=total,&format!("{changed} of {total} changed, {far} by more than one code, {very} by more than two, albedo {albedo}, old {before}"));
    }
    if cfg.only("E") {
        scene.lamp(&mut grades)?;
    }
    if let Some((avg, worst)) = old_pops {
        let (a, b) = scene.moving("cone", steps)?;
        let limit = avg * cfg.num("pop-ratio")?;
        grades.grade(
            "F moving camera",
            a <= limit,
            &format!("cone {a:.1} (worst {b}), old {avg:.1} (worst {worst}), limit {limit:.1}"),
        );
    }
    if cfg.only("G") {
        scene.rebuild(&mut grades)?;
    }
    Ok(grades.result())
}
fn main() -> std::process::ExitCode {
    finish(HELP, run, 2)
}
