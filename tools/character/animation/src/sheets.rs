//! Compose labelled PNGs from the same `mesh_do` batches used by the editor fixtures.
use crate::{
    place, read,
    rig::{rounded, Clip, Set},
    write, Result,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path, process::Command};
mod armed;
mod overlay;
mod review;
pub use armed::{aim, carry, compare, renders, Aim, Carry, Compare, Renders};
pub use overlay::{overlay, Overlay};
pub use review::{review, Review};
const MESH: &str = "target/release/examples/mesh_do";
const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";
fn directory(file: &str) -> Result {
    if let Some(dir) = Path::new(file).parent() {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}
fn safe(name: &str) -> Result {
    if name.is_empty() || name.contains(['/', '\\']) || matches!(name, "." | "..") {
        return Err(format!("invalid frame name {name}").into());
    }
    Ok(())
}
fn execute(cmd: &mut Command) -> Result {
    let out = cmd.output()?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "{grm} failed: {error}",
            grm = cmd.get_program().to_string_lossy()
        )
        .into());
    }
    Ok(())
}
fn render(tool: &str, body: &str, commands: &[Value], path: &str) -> Result {
    write(path, &commands)?;
    let temp = tempfile::tempdir_in(Path::new(path).parent().unwrap_or(Path::new(".")))?;
    let work = temp.path().join("work.gmesh");
    fs::copy(body, &work)?;
    execute(Command::new(tool).arg(work).args([path, "--no-save"]))
}
fn set(c: &Clip, name: &str) -> Value {
    json!({"command":"set_clip","name":name,"duration":c.duration,"tracks":c.tracks})
}
struct Camera {
    center: [f64; 3],
    radius: f64,
    size: usize,
}
impl Camera {
    fn view(&self, clip: &str, t: f64, yaw: f64, pitch: f64, png: &str) -> Value {
        json!({"command":"render_view","clip":clip,"time":t,"yaw":yaw,"pitch":pitch,"frame":"feature","center":self.center,"radius":self.radius,"size":self.size,"png":png})
    }
}
struct Sheet(Command);
impl Sheet {
    fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err("no frames selected for the sheet".into());
        }
        let font = Command::new("fc-match")
            .args(["-f", "%{file}", "sans"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_else(|| "sans".into());
        let mut cmd = Command::new("magick");
        cmd.args([
            "-size",
            &format!("{width}x{height}"),
            "xc:white",
            "-font",
            &font,
            "-pointsize",
            "10",
        ]);
        Ok(Self(cmd))
    }
    fn text(&mut self, x: usize, y: usize, text: &str, bright: bool) {
        let text = text.replace('%', "%%");
        let text = text
            .strip_prefix('@')
            .map_or_else(|| text.clone(), |s| format!(" @{s}"));
        self.0.args([
            "-fill",
            if bright { "#e6e6e6" } else { "black" },
            "-annotate",
            &format!("+{x}+{}", y + 10),
            &text,
        ]);
    }
    fn paste(&mut self, png: &str, x: usize, y: usize, size: usize) {
        self.0.args([
            "(",
            png,
            "-resize",
            &format!("{size}x{size}!"),
            ")",
            "-geometry",
            &format!("+{x}+{y}"),
            "-composite",
        ]);
    }
    fn save(&mut self, out: &str, limit: Option<&str>) -> Result {
        directory(out)?;
        if let Some(max) = limit {
            self.0.args(["-thumbnail", max]);
        }
        execute(self.0.args(["-alpha", "off", "-depth", "8", out]))?;
        println!("{}", fs::canonicalize(out)?.display());
        Ok(())
    }
}
#[derive(clap::Args)]
pub struct Sheets {
    /// Clip sets (default installed locomotion and directional).
    #[arg(default_values=["assets/anims/humanoid_locomotion.clips","assets/anims/humanoid_directional.clips"])]
    clips: Vec<String>,
    /// Bound body.
    #[arg(long, default_value = "genos-debug/soldier/a1/bound.gmesh")]
    body: String,
    /// Output folder.
    #[arg(long, default_value = "genos-debug/soldier/a1/sheets")]
    out: String,
    /// Filename tag.
    #[arg(long, default_value = "r1")]
    tag: String,
    /// Equally spaced frames per cycle.
    #[arg(long,default_value_t=8,value_parser=clap::value_parser!(u32).range(1..=768))]
    frames: u32,
    /// Comma-separated clip names, in display order.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Single group name (default one per gait).
    #[arg(long)]
    group: Option<String>,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
fn select(files: &[String], only: &[String]) -> Result<Vec<Clip>> {
    let mut clips = vec![];
    for path in files {
        clips.extend(read::<Set>(path)?.clips);
    }
    if !only.is_empty() {
        clips.retain(|c| only.contains(&c.name));
        clips.sort_by_key(|c| only.iter().position(|n| n == &c.name));
    }
    if clips.is_empty() {
        return Err("no matching clips".into());
    }
    for c in &clips {
        safe(&c.name)?;
    }
    Ok(clips)
}
pub fn sheets(a: &Sheets) -> Result {
    safe(&a.tag)?;
    let clips = select(&a.clips, &a.only)?;
    let frames = format!("{}/frames_{}", a.out, a.tag);
    fs::create_dir_all(&frames)?;
    let mut groups: BTreeMap<&str, Vec<&Clip>> = BTreeMap::new();
    let mut cmds = vec![];
    let cam = Camera {
        center: [0., 0.88, 0.],
        radius: 1.,
        size: 220,
    };
    for c in &clips {
        cmds.push(set(c, &c.name));
        let v = c.velocity();
        let angle = if v.length() == 0. {
            0.
        } else {
            v.x.atan2(v.z).to_degrees()
        };
        for k in 0..a.frames {
            let t = c.duration * f64::from(k) / f64::from(a.frames);
            cmds.push(cam.view(
                &c.name,
                t,
                angle + 90.,
                0.,
                &format!("{frames}/{}_{k}.png", c.name),
            ));
        }
        let g = a
            .group
            .as_deref()
            .unwrap_or_else(|| match c.name.rsplit_once('_') {
                Some((base, "f" | "fl" | "l" | "bl" | "b" | "br" | "r" | "fr")) => base,
                _ => "single",
            });
        safe(g)?;
        groups.entry(g).or_default().push(c);
    }
    render(
        &a.mesh_do,
        &a.body,
        &cmds,
        &format!("{}/render_{}.json", a.out, a.tag),
    )?;
    let count = usize::try_from(a.frames)?;
    let width = 220.min(768 / count);
    let left = (220 - width) / 2;
    for (g, cs) in groups {
        for (index, part) in cs
            .chunks(if a.group.is_some() { clips.len() } else { 8 })
            .enumerate()
        {
            let mut sheet = Sheet::new(width * count, 234 * part.len())?;
            for (i, c) in part.iter().enumerate() {
                let y = i * 234;
                sheet.text(
                    2,
                    y + 1,
                    &format!(
                        "{}  {} s  {:0.1} m/s  (frames at k/{count} of the cycle, L contact = 0)",
                        c.name,
                        c.duration,
                        c.velocity().length()
                    ),
                    false,
                );
                for k in 0..count {
                    let x = k * width;
                    sheet.0.args([
                        "(",
                        &format!("{frames}/{}_{k}.png", c.name),
                        "-crop",
                        &format!("{width}x220+{left}+0"),
                        "+repage",
                        ")",
                        "-geometry",
                        &format!("+{x}+{}", y + 14),
                        "-composite",
                        "-stroke",
                        "#c8c8c8",
                        "-draw",
                        &format!("line {x},{} {x},{}", y + 14, y + 233),
                        "-stroke",
                        "none",
                    ]);
                }
            }
            sheet.save(&format!("{}/sheet_{g}_{index}_{}.png", a.out, a.tag), None)?;
        }
    }
    Ok(())
}
#[derive(clap::Args)]
pub struct Views {
    /// Armed body.
    #[arg(long, default_value = "genos-debug/soldier/a2/armed.gmesh")]
    body: String,
    /// Baked animator clips.
    #[arg(
        long,
        default_value = "genos-debug/soldier/a2/baked/humanoid_baked.clips"
    )]
    clips: String,
    /// Output folder.
    #[arg(long, default_value = "genos-debug/soldier/a2/sheets")]
    out: String,
    /// Filename tag.
    #[arg(long, default_value = "v1")]
    tag: String,
    /// Comma-separated clip names in display order.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Comma-separated shares of the clip duration.
    #[arg(long, value_delimiter = ',', default_value = "0,0.5")]
    times: Vec<f64>,
    /// Comma-separated camera yaws in degrees.
    #[arg(
        long,
        value_delimiter = ',',
        default_value = "90,150",
        allow_hyphen_values = true
    )]
    yaws: Vec<f64>,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
impl Views {
    fn png(&self, name: &str, t: f64, yaw: f64) -> String {
        format!(
            "{}/frames_{}/{}_{t:?}_{yaw:?}.png",
            self.out, self.tag, name
        )
    }
    fn file(&self) -> String {
        format!("{}/sheet_views_{}.png", self.out, self.tag)
    }
}
pub fn views(a: &Views) -> Result {
    safe(&a.tag)?;
    let clips = select(std::slice::from_ref(&a.clips), &a.only)?;
    fs::create_dir_all(format!("{}/frames_{}", a.out, a.tag))?;
    let mut cmds = vec![];
    let cam = Camera {
        center: [0., 1., 0.2],
        radius: 0.85,
        size: 190,
    };
    let mut sheet = Sheet::new(190 * a.times.len() * a.yaws.len(), 204 * clips.len())?;
    for (i, c) in clips.iter().enumerate() {
        cmds.push(set(c, &c.name));
        let mut labels = vec![];
        for &share in &a.times {
            for &yaw in &a.yaws {
                let png = a.png(&c.name, share, yaw);
                cmds.push(cam.view(
                    &c.name,
                    (share * c.duration).min(c.duration - 1. / 60.),
                    yaw,
                    8.,
                    &png,
                ));
                sheet.paste(&png, 190 * labels.len(), 204 * i + 14, 190);
                labels.push(format!("t {share:0.2}  yaw {yaw:0.0}"));
            }
        }
        sheet.text(
            2,
            i * 204 + 1,
            &format!("{}   {}", c.name, labels.join("  |  ")),
            false,
        );
    }
    render(
        &a.mesh_do,
        &a.body,
        &cmds,
        &format!("{}/views_{}.json", a.out, a.tag),
    )?;
    sheet.save(&a.file(), None)
}
