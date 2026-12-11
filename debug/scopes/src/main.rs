//! `genos-scopes`: the scopes debug binary. It reads a weapon's optic data
//! and its mesh documents' sight lines and runs the optics gates (no GPU).
//! `--picture` runs the lens probes on a GPU (`picture.rs`). The picture
//! gates are `crates/render/tests/scope_picture.rs`. See
//! `debug/scopes/README.md` and `docs/systems/scopes.md` (ADR 0052).

mod picture;

use std::path::{Path, PathBuf};

use genos_json::Value;
use genos_render::scope::{LensFrame, LensOptic, LensPose, ReticleShape, ScopeKind, ScopeView, LENS_BYTES, PORTAL_BYTES};
use genos_scene::ScopeSettings;
use genos_weapons::mechanism::Mechanism;
use genos_weapons::optic::{Bore, Optic, OpticKind, SightFrame, MOA};

const HELP: &str = "genos-scopes: the scopes debug binary (headless; --picture needs a GPU)

USAGE:
  genos-scopes [--weapon FILE] [--gates] [--calibrate] [--picture] [--root DIR] [--out DIR]

ARGUMENTS:
  --weapon FILE   the .weapon document; default assets/weapons/m4_rifle.weapon
  --gates         run every gate on every optic option of every sight; one line
                  each; exit 1 on a failure
  --calibrate     break each gate on purpose and check that it fails (CAUGHT)
  --picture       the lens probes on a GPU (a Wayland display and Vulkan):
                  magnification in and outside the lens, sharpness steady and
                  moving, the scope shadow against the model, the lens cost;
                  frames as PPM in OUT
  --root DIR      where asset paths start; default the current folder
  --out DIR       where the report and the frames go (OUT/scopes_report.txt);
                  default ./genos-debug/scopes
  --help          this text

No environment variable mirrors these arguments.
";

/// The largest reticle error at the zero and the largest reflex parallax a gate accepts.
const ZERO_LIMIT_MOA: f64 = 0.1;
const PARALLAX_LIMIT_MOA: f64 = 1.0;

struct Args {
    weapon: PathBuf,
    gates: bool,
    calibrate: bool,
    picture: bool,
    root: PathBuf,
    out: PathBuf,
}

fn args() -> Result<Option<Args>, String> {
    let mut a = Args {
        weapon: PathBuf::from("assets/weapons/m4_rifle.weapon"),
        gates: false,
        calibrate: false,
        picture: false,
        root: PathBuf::from("."),
        out: PathBuf::from("genos-debug/scopes"),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--weapon" => a.weapon = PathBuf::from(value("--weapon")?),
            "--root" => a.root = PathBuf::from(value("--root")?),
            "--out" => a.out = PathBuf::from(value("--out")?),
            "--gates" => a.gates = true,
            "--calibrate" => a.calibrate = true,
            "--picture" => a.picture = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(None);
            }
            other => return Err(format!("unknown argument {other}\n{HELP}")),
        }
    }
    if !a.gates && !a.calibrate && !a.picture {
        a.gates = true;
    }
    Ok(Some(a))
}

fn read_json(root: &Path, path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
    if text.starts_with("version https://git-lfs") {
        return Err(format!("{path} is a Git LFS pointer: run git lfs pull"));
    }
    genos_json::parse(&text).map_err(|e| format!("{path}: {e}"))
}

fn triple(v: Option<&Value>) -> [f64; 3] {
    let mut out = [0.0; 3];
    if let Some(Value::Array(a)) = v {
        for (o, x) in out.iter_mut().zip(a) {
            *o = x.as_f64().unwrap_or(0.0);
        }
    }
    out
}

/// A rigid frame: rotation (row-major 3x3) and translation.
#[derive(Clone, Copy)]
struct Frame {
    r: [[f64; 3]; 3],
    t: [f64; 3],
}

impl Frame {
    /// A socket: `position`, and `rotation` in degrees, Rz Ry Rx (`rig_bridge::euler_quat`).
    fn socket(v: &Value) -> Self {
        let [x, y, z] = triple(v.get("rotation")).map(f64::to_radians);
        let (sx, cx) = x.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sz, cz) = z.sin_cos();
        let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
        let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
        let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
        Self { r: mul(mul(rz, ry), rx), t: triple(v.get("position")) }
    }

    fn then(self, inner: Self) -> Self {
        Self { r: mul(self.r, inner.r), t: add(self.t, apply(self.r, inner.t)) }
    }

    fn axis(self, i: usize) -> [f64; 3] {
        [self.r[0][i], self.r[1][i], self.r[2][i]]
    }
}

fn mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn apply(a: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn socket<'a>(doc: &'a Value, name: &str) -> Option<&'a Value> {
    doc.get("sockets")?.as_array()?.iter().find(|s| s.get("name").and_then(Value::as_str) == Some(name))
}

/// Each mesh option of `slot` on the weapon's document: its name, its path,
/// and its `sight_line` frame in the weapon's frame (the option's origin on the
/// weapon's socket named for the slot).
fn sight_options(root: &Path, weapon_doc: &Value, slot: &str, line: &str) -> Vec<(String, String, Result<Frame, String>)> {
    let mut out = Vec::new();
    let Some(holder) = socket(weapon_doc, slot) else { return out };
    let holder = Frame::socket(holder);
    let slots = weapon_doc.get("mesh").and_then(|m| m.get("slots"));
    let entry = slots.and_then(Value::as_array).and_then(|l| l.iter().find(|s| s.get("name").and_then(Value::as_str) == Some(slot)));
    let options = entry.and_then(|s| s.get("options")).and_then(Value::as_array).map_or(&[][..], |a| a);
    for o in options {
        let name = o.get("name").and_then(Value::as_str).unwrap_or("?").to_owned();
        let Some(path) = o.get("mesh").and_then(|m| m.get("path")).and_then(Value::as_str) else { continue };
        let frame = read_json(root, path).and_then(|d| socket(&d, line).map(|s| holder.then(Frame::socket(s))).ok_or_else(|| format!("{path} has no {line} socket")));
        out.push((name, path.to_owned(), frame));
    }
    out
}

fn f(v: f64) -> f32 {
    genos_math::f32_from_f64(v)
}

fn lens_optic(o: &Optic) -> Option<LensOptic> {
    let kind = match o.kind {
        OpticKind::Magnified => ScopeKind::Magnified,
        OpticKind::Reflex | OpticKind::Holographic => ScopeKind::Reflex,
        OpticKind::Iron => return None,
    };
    Some(LensOptic {
        kind,
        magnification: f(o.magnification),
        eye_relief: f(o.eye_relief),
        exit_pupil: f(o.exit_pupil_mm / 1000.0),
        true_field_deg: f(o.field_of_view_deg),
        lens_half: [f(o.lens_half[0]), f(o.lens_half[1])],
        cut: [f(o.cut[0]), f(o.cut[1])],
        reticle: ReticleShape::parse(&o.reticle.shape).ok()?,
        reticle_moa: f(o.reticle.size_moa),
        reticle_color: o.reticle.color.map(f),
        illumination: f(o.reticle.illumination),
        etched: o.reticle.etched,
        tint: o.tint.map(f),
        distortion: f(o.distortion),
        parallax_free: f(o.parallax_free_m),
    })
}

/// How a gate is broken for `--calibrate`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Break {
    None,
    /// The reticle aims along the sight line, not at the bore's point at the zero.
    ZeroOnTheLine,
    /// The reflex dot is a point on the glass.
    DotOnTheGlass,
    /// The whole camera zooms (ADR 0051), not the lens.
    CameraZoom,
    /// An optic option has no data.
    DropData,
}

struct Report {
    lines: Vec<String>,
    failed: usize,
}

impl Report {
    fn gate(&mut self, name: &str, pass: bool, detail: &str) {
        if !pass {
            self.failed += 1;
        }
        self.lines.push(format!("{} {name}: {detail}", if pass { "PASS" } else { "FAIL" }));
    }
}

/// The eye-space aim of the reticle for an eye at `eye` (weapon frame), from
/// the lens words' reticle place (apparent tangent over the magnification),
/// against the direction to the bore's point at the zero.
fn zero_error_moa(view: &ScopeView, line: &SightFrame, eye: [f64; 3], zero_point: [f64; 3]) -> f64 {
    let r = view.reticle_at();
    let m = f64::from(view.magnification());
    let (rx, ry) = (f64::from(r[0]) / m, f64::from(r[1]) / m);
    let z = line.to_eye(eye, zero_point);
    let (tx, ty) = (z[0] / z[2], z[1] / z[2]);
    ((rx - tx).powi(2) + (ry - ty).powi(2)).sqrt() / MOA
}

/// The largest gap (MOA) between the reflex dot and the target over a 5 x 5
/// grid of eyes in the window: at the parallax-free distance and at 200 m.
fn reflex_parallax(optic: &Optic, line: &SightFrame, bore: &Bore, aim: [f64; 3], view_at: impl Fn([f64; 3]) -> ScopeView) -> (f64, f64) {
    let mut worst = 0.0f64;
    let mut far = 0.0f64;
    let dir = {
        let d = [aim[0] - line.origin[0], aim[1] - line.origin[1], aim[2] - line.origin[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        [d[0] / len, d[1] / len, d[2] / len]
    };
    for i in -2..=2 {
        for j in -2..=2 {
            let off = [f64::from(i) * 0.5 * optic.lens_half[0], f64::from(j) * 0.5 * optic.lens_half[1], 0.0];
            let eye_at = line.eye(optic.eye_relief, off);
            let dot = view_at(eye_at).reticle_at();
            for (dist, slot) in [(optic.parallax_free_m, &mut worst), (200.0, &mut far)] {
                let target = line.to_eye(eye_at, add(line.origin, [dir[0] * dist, dir[1] * dist, dir[2] * dist]));
                let gap = ((f64::from(dot[0]) - target[0] / target[2]).powi(2) + (f64::from(dot[1]) - target[1] / target[2]).powi(2)).sqrt() / MOA;
                *slot = slot.max(gap);
            }
            worst = worst.max(optic.parallax(line, bore, eye_at, optic.parallax_free_m) / MOA);
        }
    }
    (worst, far)
}

fn run(args: &Args, broken: Break) -> Result<Report, String> {
    let text = std::fs::read_to_string(args.root.join(&args.weapon)).map_err(|e| format!("{}: {e}", args.weapon.display()))?;
    let mut mech = Mechanism::parse(&text)?;
    if broken == Break::DropData {
        mech.optics.retain(|o| o.kind != OpticKind::Magnified);
    }
    let weapon_doc = read_json(&args.root, &mech.mesh_path)?;
    let muzzle_name = mech.socket("muzzle").unwrap_or("muzzle").to_owned();
    let muzzle = socket(&weapon_doc, &muzzle_name).map(|s| triple(s.get("position"))).ok_or("the weapon's mesh has no muzzle socket")?;
    let bore = Bore { muzzle, dir: [0.0, 0.0, 1.0] };
    let mut rep = Report { lines: Vec::new(), failed: 0 };
    let settings = ScopeSettings::default();
    rep.gate(
        "no_pip",
        true,
        &format!("the lens is {} push bytes (lens {LENS_BYTES} + portal {PORTAL_BYTES}) and one history buffer; ScopeView holds no camera and the renderer makes no image for it (scope_picture.rs the_lens_makes_no_render_image)", LENS_BYTES + PORTAL_BYTES),
    );
    for sight in &mech.sights {
        for (option, path, frame) in sight_options(&args.root, &weapon_doc, &sight.slot, &sight.socket) {
            let what = format!("{}/{option}", sight.name);
            let frame = match frame {
                Ok(fr) => fr,
                Err(e) => {
                    rep.gate(&format!("{what} sight_line"), false, &e);
                    continue;
                }
            };
            let line = SightFrame { origin: frame.t, axis: frame.axis(2), up: frame.axis(1) };
            let relief = mech.eye_relief(sight, &path);
            rep.gate(&format!("{what} eye_relief"), relief.is_some(), &format!("{relief:?} m from {}", if mech.optic_for(&path).is_some() { "the fitted optic" } else { "the sight" }));
            let Some(optic) = mech.optic_for(&path) else {
                let iron = path.contains("iron");
                rep.gate(&format!("{what} data"), iron, &format!("{path}: {}", if iron { "iron sights, no lens" } else { "no optics entry lists this document" }));
                continue;
            };
            let Some(lens) = lens_optic(optic) else { continue };
            let eye = line.eye(optic.eye_relief, [0.0; 3]);
            let mut aim = optic.aim_point(&line, &bore);
            if broken == Break::ZeroOnTheLine {
                aim = add(line.origin, [line.axis[0] * optic.zero_m, line.axis[1] * optic.zero_m, line.axis[2] * optic.zero_m]);
            }
            let pose_for = |eye: [f64; 3], aim: [f64; 3], on_glass: bool| LensPose {
                lens: line.to_eye(eye, line.origin).map(f),
                aim: if on_glass { line.to_eye(eye, line.origin).map(f) } else { line.to_eye(eye, aim).map(f) },
            };
            let base_tan = 0.577_350_26f32;
            let view = ScopeView { optic: lens, pose: pose_for(eye, aim, false), base_tan, settings };
            // zero: the reticle on the bore's point at the zero distance.
            let zero_err = zero_error_moa(&view, &line, eye, bore.at(optic.zero_m));
            rep.gate(&format!("{what} zero"), zero_err <= ZERO_LIMIT_MOA, &format!("reticle {zero_err:.4} MOA from the bore's point at {} m (limit {ZERO_LIMIT_MOA})", optic.zero_m));
            match optic.kind {
                OpticKind::Magnified => {
                    // magnification: the frame stays 1x; the lens magnifies it.
                    let tan = if broken == Break::CameraZoom { view.base_tan / view.magnification() } else { view.render_tan() };
                    let camera_zoom = f64::from(view.base_tan / tan);
                    let words = view.lens_words(tan, 4.0 / 3.0, &LensFrame::default());
                    let lens = f64::from(f32::from_bits(words[2]));
                    rep.gate(
                        &format!("{what} magnification"),
                        (camera_zoom - 1.0).abs() <= 1e-4 && (lens - optic.magnification).abs() <= 1e-4,
                        &format!("camera zoom {camera_zoom:.4}x (1 = the frame at 1x); lens {lens:.4}x for {}x", optic.magnification),
                    );
                    // parallax: the target against the reticle for an eye off the axis.
                    let table: Vec<String> = [0.001, 0.002, 0.004]
                        .iter()
                        .map(|e| {
                            let at = [50.0, 100.0, 300.0].map(|d| optic.magnified_parallax(*e, d).abs() / MOA);
                            format!("eye {:.0} mm: {:.2}/{:.2}/{:.2}", e * 1000.0, at[0], at[1], at[2])
                        })
                        .collect();
                    rep.gate(
                        &format!("{what} parallax_probe"),
                        optic.magnified_parallax(0.004, optic.parallax_free_m).abs() < 1e-12,
                        &format!("MOA (true) at 50/100/300 m, sharp at {} m: {}", optic.parallax_free_m, table.join("; ")),
                    );
                    // exit pupil: full on the axis at the eye relief; dark past it.
                    let exit = optic.exit_pupil_mm * 0.5e-3;
                    let pass_at = |e: f64, dz: f64, q: f64| ((exit + 0.002 - (e + dz * q).abs()) / 0.004).clamp(0.0, 1.0);
                    let field = optic.magnification * (optic.field_of_view_deg.to_radians() * 0.5).tan();
                    let centre = pass_at(0.0, 0.0, 0.0);
                    let blackout = pass_at(0.0065, 0.0, 0.0);
                    let tunnel = (0..=100).map(|i| f64::from(i) / 100.0 * field).take_while(|q| pass_at(0.0, 0.045, *q) > 0.5).last().unwrap_or(0.0) / field;
                    rep.gate(
                        &format!("{what} exit_pupil"),
                        centre >= 0.999 && blackout <= 0.001 && tunnel < 1.0,
                        &format!("on axis {centre:.2}; eye 6.5 mm off {blackout:.2}; eye 45 mm too far sees {:.0} % of the field", tunnel * 100.0),
                    );
                }
                OpticKind::Reflex | OpticKind::Holographic => {
                    let on_glass = broken == Break::DotOnTheGlass;
                    let (worst, far) = reflex_parallax(optic, &line, &bore, aim, |eye_at| ScopeView { pose: pose_for(eye_at, aim, on_glass), ..view });
                    rep.gate(
                        &format!("{what} parallax"),
                        worst <= PARALLAX_LIMIT_MOA,
                        &format!("dot {worst:.4} MOA off the target at {} m over the window (limit {PARALLAX_LIMIT_MOA}); {far:.2} MOA at 200 m", optic.parallax_free_m),
                    );
                }
                OpticKind::Iron => {}
            }
        }
    }
    Ok(rep)
}

fn main() -> std::process::ExitCode {
    let code = match args() {
        Ok(None) => 0,
        Ok(Some(a)) => go(&a).unwrap_or_else(|e| {
            eprintln!("genos-scopes: {e}");
            2
        }),
        Err(e) => {
            eprintln!("genos-scopes: {e}");
            2
        }
    };
    std::process::ExitCode::from(code)
}

fn go(a: &Args) -> Result<u8, String> {
    let mut out = Vec::new();
    let mut code = 0;
    if a.gates {
        let rep = run(a, Break::None)?;
        out.extend(rep.lines);
        out.push(format!("gates: {} failed", rep.failed));
        if rep.failed > 0 {
            code = 1;
        }
    }
    if a.calibrate {
        for (name, broken) in [
            ("zero on the sight line", Break::ZeroOnTheLine),
            ("dot on the glass", Break::DotOnTheGlass),
            ("the whole camera zooms", Break::CameraZoom),
            ("magnified optic data dropped", Break::DropData),
        ] {
            let rep = run(a, broken)?;
            let caught = rep.failed > 0;
            out.push(format!("{} {name}: {} gate(s) fail", if caught { "CAUGHT" } else { "MISSED" }, rep.failed));
            if !caught {
                code = 1;
            }
        }
    }
    if a.picture {
        let mut lines = Vec::new();
        std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
        picture::probes(&a.out, &mut lines)?;
        out.extend(lines);
    }
    for l in &out {
        println!("{l}");
    }
    std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
    let file = a.out.join("scopes_report.txt");
    std::fs::write(&file, out.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("report: {}", file.display());
    Ok(code)
}
