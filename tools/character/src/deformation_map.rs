//! Depth-tested, fixed-scale deformation maps. The clip maxima use bind geometry.
use crate::{
    deformation::{DeformationScan, Fields, Limits},
    Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const W: usize = 1000;
const H: usize = 712;
const PANEL: Vec3 = Vec3::new(1000., 712., 0.);
const WIDTH: usize = 1564;
const TOPOLOGY: [&str; 3] = ["aspect", "corner_deg", "bend_deg"];
const RAMP: [[u8; 3]; 9] = [
    [0, 0, 6],
    [34, 12, 73],
    [85, 15, 108],
    [142, 35, 104],
    [196, 57, 80],
    [238, 100, 36],
    [251, 166, 9],
    [243, 222, 67],
    [255, 255, 181],
];
fn color(f: f64) -> [u8; 3] {
    if !f.is_finite() {
        return [98, 110, 122];
    }
    let t = f.clamp(0., 1.) * 8.;
    let i = t.to_usize().unwrap_or_default().min(7);
    let p = t - i.to_f64().unwrap_or_default();
    [0, 1, 2].map(|k| {
        (f64::from(RAMP[i][k]) * (1. - p) + f64::from(RAMP[i + 1][k]) * p)
            .to_u8()
            .unwrap_or_default()
    })
}
fn field(name: &str) -> (&'static str, f64, f64, f64, &'static str) {
    match name {
        "aspect" => ("Aspect ratio", 1., 8., 5., ":1"),
        "corner_deg" => ("Corner narrowing", 0., 70., 70., "°"),
        "bend_deg" => ("Internal quad bend", 0., 60., 45., "°"),
        "stretch" => ("Stretch", 1., 2.5, 2., "×"),
        "compression" => ("Compression", 1., 4., 3., "×"),
        "twist_deg" => ("Twist", 0., 45., 35., "°"),
        "fold_deg" => ("Fold", 0., 120., 90., "°"),
        "shear_deg" => ("Shear", 0., 80., 60., "°"),
        "area_loss" => ("Area loss", 1., 3., 2., "×"),
        "area_gain" => ("Area gain", 1., 3., 2., "×"),
        _ => ("Crowding", 1., 3., 2., "×"),
    }
}
fn project(poses: &[&[Vec3]], view: [f64; 2]) -> Vec<Vec<Vec3>> {
    let (sy, cy) = view[0].to_radians().sin_cos();
    let (sp, cp) = view[1].to_radians().sin_cos();
    let mut scale = f64::INFINITY;
    let mut frames = vec![];
    for points in poses {
        let mut rows = vec![];
        let mut lo = Vec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for p in *points {
            let depth = p.x * sy + p.z * cy;
            let v = Vec3::new(
                p.x * cy - p.z * sy,
                depth * sp - p.y * cp,
                depth * cp + p.y * sp,
            );
            lo = lo.min(v);
            hi = hi.max(v);
            rows.push(v);
        }
        let extent = hi - lo;
        scale = scale.min(PANEL.x / extent.x).min(PANEL.y / extent.y);
        for p in &mut rows {
            *p -= (lo + hi) * 0.5;
        }
        frames.push(rows);
    }
    for p in frames.iter_mut().flatten() {
        p.x = p.x * scale * 0.94 + PANEL.x / 2.;
        p.y = p.y * scale * 0.94 + PANEL.y / 2.;
    }
    frames
}
#[expect(
    clippy::many_single_char_names,
    reason = "Barycentric coordinates in projected triangle ABC"
)]
fn visible(points: &[Vec3], scan: &DeformationScan) -> Result<Vec<usize>> {
    let mut owners = vec![usize::MAX; W * H];
    let mut depth = vec![f64::NEG_INFINITY; W * H];
    for (tri, &parent) in scan.triangles.iter().zip(&scan.parents) {
        let [a, b, c] = tri.map(|i| points[i]);
        let lo = a.min(b).min(c).floor();
        let hi = a.max(b).max(c).ceil();
        let ab = b - a;
        let ac = c - a;
        let det = ab.cross(ac).z;
        if det.abs() <= 1e-10 {
            continue;
        }
        let index = |v: f64| v.to_usize().unwrap_or_default();
        for y in index(lo.y)..index(hi.y).min(H) {
            for x in index(lo.x)..index(hi.x).min(W) {
                let p = Vec3::new(
                    x.to_f64().unwrap_or_default() + 0.5,
                    y.to_f64().unwrap_or_default() + 0.5,
                    0.,
                ) - a;
                let u = p.cross(ac).z / det;
                let v = ab.cross(p).z / det;
                if u.min(v).min(1. - u - v) < -1e-8 {
                    continue;
                }
                let z = a.z + ab.z * u + ac.z * v;
                let k = y * W + x;
                if z >= depth[k] {
                    depth[k] = z;
                    owners[k] = parent;
                }
            }
        }
    }
    if owners.iter().all(|&id| id == usize::MAX) {
        return Err("No visible faces. Try another --view YAW PITCH".into());
    }
    Ok(owners)
}
struct Image {
    pixels: Vec<u8>,
    draw: Command,
}
impl Image {
    fn new(rows: usize) -> Self {
        let height = 88 + 438 * rows;
        let font = Command::new("fc-match")
            .args(["-f", "%{file}", "Liberation Sans"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_else(|| "sans".into());
        let mut draw = Command::new("magick");
        draw.args([
            "-size",
            &format!("{WIDTH}x{height}"),
            "-depth",
            "8",
            "rgb:-",
            "-font",
            &font,
            "-fill",
            "white",
        ]);
        Self {
            draw,
            pixels: [20, 27, 36].repeat(WIDTH * height),
        }
    }
    fn label(&mut self, x: usize, y: usize, size: usize, text: &str) {
        self.draw.args([
            "-pointsize",
            &size.to_string(),
            "-annotate",
            &format!("+{x}+{}", y + size),
            &text.replace('%', "%%"),
        ]);
    }
    fn pixel(&mut self, x: usize, y: usize, rgb: [u8; 3]) {
        let i = 3 * (y * WIDTH + x);
        self.pixels[i..i + 3].copy_from_slice(&rgb);
    }
    fn tile(&mut self, x: usize, y: usize, owners: &[usize], colors: &[[u8; 3]]) {
        let sample = |i: usize| {
            let id = owners[i];
            if id == usize::MAX {
                return [35, 45, 57];
            }
            if i < W || i.is_multiple_of(W) || owners[i - 1] != id || owners[i - W] != id {
                [0, 1, 2].map(|k| {
                    [43, 64, 82][k]
                        + (u16::from(colors[id][k]) * 45 / 100)
                            .to_u8()
                            .unwrap_or_default()
                })
            } else {
                colors[id]
            }
        };
        for row in 0..H / 2 {
            for col in 0..W / 2 {
                let i = 2 * (row * W + col);
                let pixels = [i, i + 1, i + W, i + W + 1].map(sample);
                self.pixel(
                    x + col,
                    y + row,
                    [0, 1, 2].map(|k| {
                        (pixels.iter().map(|p| u16::from(p[k])).sum::<u16>() / 4)
                            .to_u8()
                            .unwrap_or_default()
                    }),
                );
            }
        }
    }
    fn save(&mut self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut child = self.draw.arg(path).stdin(Stdio::piped()).spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or("Missing ImageMagick input")?
            .write_all(&self.pixels);
        if !child.wait()?.success() {
            return Err("Could not write heatmap".into());
        }
        sent?;
        Ok(())
    }
}
pub struct Map<'a> {
    pub clip: Option<&'a str>,
    pub time: Option<f64>,
    pub metric: &'a str,
    pub view: [f64; 2],
    pub limits: &'a Limits,
    pub peaks: Option<&'a Fields>,
}
struct Panel<'a> {
    title: &'a str,
    name: &'a str,
    field: &'a [f64],
    visible: &'a [usize],
    scan: &'a DeformationScan,
}
impl Panel<'_> {
    fn paint(&self, image: &mut Image, x: usize, y: usize, limits: &Limits) -> Value {
        let mut values = vec![f64::NAN; self.scan.ids.len()];
        for (&i, &v) in self.scan.parents.iter().zip(self.field) {
            values[i] = values[i].max(v);
        }
        let (label, lo, hi, guide, unit) = field(self.name);
        let limit = limits.get(self.name).copied().unwrap_or(guide);
        let colors: Vec<_> = values.iter().map(|v| color((v - lo) / (hi - lo))).collect();
        image.tile(x, y + 32, self.visible, &colors);
        let title = format!("{}   /   {label}", self.title);
        image.label(x, y, if title.len() > 28 { 15 } else { 18 }, &title);
        for i in 0..112 {
            for j in 0..12 {
                image.pixel(
                    x + 312 + i,
                    y + 5 + j,
                    color(i.to_f64().unwrap_or_default() / 111.),
                );
            }
        }
        let corner = self.name == "corner_deg";
        let shown = |v: f64| if corner { 90. - v } else { v };
        image.label(x + 268, y + 2, 15, &format!("{}{unit}", shown(lo)));
        image.label(x + 431, y + 2, 15, &format!("{}{unit}", shown(hi)));
        let Some((i, &peak)) = values
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, v)| v.is_finite())
            .max_by(|a, b| a.1.total_cmp(b.1))
        else {
            image.label(x, y + 395, 16, "No measurements");
            return json!({"threshold":limit,"faces_above":null});
        };
        let count = values.iter().filter(|&&v| v > limit).count();
        let id = self.scan.ids[i];
        let visible = self.visible.contains(&i);
        let desc = if corner {
            format!("with a corner < {}°", shown(limit))
        } else {
            format!("above {limit}{unit}")
        };
        image.label(
            x,
            y + 395,
            16,
            &format!(
                "{count} {} {desc}",
                if count == 1 { "face" } else { "faces" }
            ),
        );
        image.label(
            x + 275,
            y + 395,
            16,
            &format!(
                "{} {:.2}{unit}   #{id}{}",
                if corner { "Min" } else { "Max" },
                shown(peak),
                if visible { "" } else { " hidden" }
            ),
        );
        json!({"threshold":limit,"faces_above":count,"face":id,"visible":visible})
    }
}
impl Map<'_> {
    fn draw(&self, scan: &DeformationScan, posed: &[Vec3]) -> Result<(Image, Value)> {
        let bind = scan.fields(&scan.rest)?;
        let mut surfaces = vec![scan.rest.as_slice()];
        let quads = scan.has_quads();
        let last = match self.metric {
            "aspect" | "bend_deg" | "corner_deg" | "stretch" | "compression" => {
                if quads {
                    "twist_deg"
                } else {
                    "fold_deg"
                }
            }
            name => name,
        };
        let strain = ["stretch", "compression", last];
        let mut rows = vec![("bind", "Bind", if quads { TOPOLOGY } else { strain }, &bind)];
        let fields;
        if self.time.is_some() {
            surfaces.push(posed);
            fields = scan.fields(posed)?;
            if quads {
                rows.push(("posed", "Posed", TOPOLOGY, &fields));
            }
            rows.push(("posed", "Posed", strain, &fields));
            if let Some(max) = self.peaks {
                rows.push(("clip", "Clip max on bind", strain, max));
            }
        }
        let views = project(&surfaces, self.view)
            .iter()
            .map(|v| visible(v, scan))
            .collect::<Result<Vec<_>>>()?;
        let mut image = Image::new(rows.len());
        let subject = self.time.map_or_else(
            || "Bind pose".into(),
            |t| format!("{}    /    {t} s", self.clip.unwrap_or_default()),
        );
        image.label(16, 10, 26, &format!("Mesh deformation    /    {subject}"));
        image.label(16,47,17,&format!("{} faces    ·    Same face IDs and scale    ·    Counts include hidden faces    ·    Gray indicates unavailable measurements",scan.ids.len()));
        image.label(
            1300,
            47,
            17,
            &format!("Yaw {}°    Pitch {}°", self.view[0], self.view[1]),
        );
        let mut counts = json!({});
        for (row, (key, title, names, scores)) in rows.into_iter().enumerate() {
            for (col, name) in names.into_iter().enumerate() {
                let panel = Panel {
                    title,
                    name,
                    field: scores
                        .get(name)
                        .ok_or_else(|| format!("Unknown metric {name}"))?,
                    visible: &views[usize::from(key == "posed")],
                    scan,
                };
                counts[key][name] =
                    panel.paint(&mut image, 16 + 516 * col, 84 + 438 * row, self.limits);
            }
        }
        Ok((image, counts))
    }
    /// Write the map and report panel counts, source pose and camera.
    /// # Errors
    /// Fails on bad surfaces, invisible geometry or image writer errors.
    pub fn save(&self, scan: &DeformationScan, posed: &[Vec3], path: &Path) -> Result<Value> {
        let (mut image, counts) = self.draw(scan, posed)?;
        image.save(path)?;
        Ok(
            json!({"path":path,"time":self.time,"peak":self.metric,"view":self.view,"counts":counts}),
        )
    }
}

#[test]
fn hidden_stretch_counts_once_but_only_the_back_view_shows_the_hot_patch() -> Result<()> {
    let mesh = json!({"vertices":[[1,0,0,1],[2,1,0,1],[3,1,1,1],[4,0,1,1],[5,0,0,0],[6,0.4,0,0],[7,0.4,1,0],[8,0,1,0],[9,1.1,0,1],[10,1.2,0,1],[11,1.1,0.1,1]],"faces":[[141,[1,2,3,4]],[12,[5,6,7,8]],[328,[9,10,11]]]});
    let scan = DeformationScan::new(&mesh, None, &[], None)?;
    let mut pose = scan.rest.clone();
    pose[5].x = 1.;
    pose[6].x = 1.;
    for (yaw, visible) in [(0., false), (180., true)] {
        let map = Map {
            clip: Some("slide"),
            time: Some(0.5),
            metric: "stretch",
            view: [yaw, 0.],
            limits: &Limits::new(),
            peaks: None,
        };
        let (image, counts) = map.draw(&scan, &pose)?;
        let stretch = &counts["posed"]["stretch"];
        assert_eq!(stretch["faces_above"], 1);
        assert_eq!(stretch["face"], 12);
        assert_eq!(stretch["visible"], visible);
        let yellow = image
            .pixels
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p[0] > 230 && p[1] > 215 && p[2] < 200)
            .count();
        assert!(
            if visible {
                yellow > 50_000
            } else {
                yellow < 5000
            },
            "{yellow} yellow pixels"
        );
    }
    Ok(())
}
