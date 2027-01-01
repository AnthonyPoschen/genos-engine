use super::{
    execute, fs, json, place, read, render, safe, select, set, write, BTreeMap, Camera, Command,
    Path, Result, Set, Sheet, Value, MESH, SOLDIER,
};
use serde::Deserialize;
fn armed(tool: &str, soldier: &str, work: &str, arm: &str) -> Result<String> {
    let slots: &[&str] = match arm {
        "m4_rifle" => &["foregrip", "optic", "magazine", "muzzle"],
        "pistol" => &[],
        "ak_rifle" => &["stock", "handguard", "rear_sight", "magazine", "muzzle"],
        _ => return Err(format!("unknown weapon {arm}").into()),
    };
    fs::create_dir_all(work)?;
    let out = format!("{work}/armed_{arm}.gmesh");
    if Path::new(&out).is_file() {
        return Ok(out);
    }
    let dir = tempfile::tempdir_in(work)?;
    let mut cmds = vec![];
    for slot in std::iter::once("body").chain(slots.iter().copied()) {
        let path = dir.path().join(format!("{slot}.json"));
        place::run(&place::Options {
            rifle: format!("assets/meshes/{arm}.json"),
            out: path.display().to_string(),
            weapon_socket: place::SOCKET.into(),
            attachment: (slot != "body").then(|| slot.into()),
        })?;
        cmds.push(json!({"command":"import_document","path":path,"part":format!("{arm}_{slot}"),"bone":"weapon"}));
    }
    let tmp = dir.path().join("armed.gmesh");
    let batch = dir.path().join("arm.json");
    fs::copy(soldier, &tmp)?;
    write(&batch, &cmds)?;
    execute(Command::new(tool).arg(&tmp).arg(batch))?;
    fs::rename(tmp, &out)?;
    Ok(out)
}
#[derive(clap::Args)]
pub struct Carry {
    /// Posed carry clips.
    #[arg(long)]
    clips: String,
    /// Sheet PNG.
    #[arg(long)]
    out: String,
    /// Armed mesh cache and frames.
    #[arg(long, default_value = "genos-debug/soldier/a6/render")]
    work: String,
    /// Optional header.
    #[arg(long, default_value = "")]
    title: String,
    /// Camera yaw in degrees.
    #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
    yaw: f64,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
pub fn carry(a: &Carry) -> Result {
    let clips = select(std::slice::from_ref(&a.clips), &[])?;
    let mut rows = vec![];
    for arm in ["m4_rifle", "pistol", "ak_rifle"] {
        let mut cmds = vec![];
        for c in clips
            .iter()
            .filter(|c| c.name.starts_with(&format!("{arm}_")))
        {
            cmds.push(set(c, &c.name));
            let mut tiles = vec![];
            let cam = Camera {
                size: 150,
                center: [0., if c.name.contains("crouch") { 0.75 } else { 1. }, 0.1],
                radius: 0.9,
            };
            for i in 0..5 {
                let side = i == 4;
                let phase = f64::from(i % 4) * 0.25;
                let png = format!("{}/{}_{i}.png", a.work, c.name);
                cmds.push(cam.view(
                    &c.name,
                    phase * c.duration,
                    if side { 90. } else { a.yaw },
                    8.,
                    &png,
                ));
                tiles.push((
                    png,
                    format!(
                        "{} {}",
                        c.name,
                        if side {
                            "side".into()
                        } else {
                            format!("{phase:0.2}")
                        }
                    ),
                ));
            }
            rows.push(tiles);
        }
        if !cmds.is_empty() {
            let body = armed(&a.mesh_do, SOLDIER, &a.work, arm)?;
            render(
                &a.mesh_do,
                &body,
                &cmds,
                &format!("{}/cmds_{arm}.json", a.work),
            )?;
        }
    }
    let top = usize::from(!a.title.is_empty()) * 14;
    let mut sheet = Sheet::new(750, top + rows.len() * 164)?;
    if top > 0 {
        sheet.text(3, 1, &a.title, false);
    }
    for (i, row) in rows.iter().enumerate() {
        for (j, (png, label)) in row.iter().enumerate() {
            sheet.text(j * 150 + 2, top + i * 164 + 1, label, false);
            sheet.paste(png, j * 150, top + i * 164 + 14, 150);
        }
    }
    sheet.save(&a.out, Some("768x4000>"))
}
#[derive(clap::Args)]
pub struct Aim {
    /// Repeat LABEL=CLIPS[:LOG] in display order.
    #[arg(long, required = true)]
    row: Vec<String>,
    /// Sheet PNG.
    #[arg(long)]
    out: String,
    /// Armed mesh cache and frames.
    #[arg(long, default_value = "genos-debug/soldier/a7/render")]
    work: String,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
#[derive(clap::Args)]
pub struct Compare {
    /// Repeat LABEL=CLIPS[:LOG] in display order.
    #[arg(long, required = true)]
    row: Vec<String>,
    /// Sheet PNG.
    #[arg(long)]
    out: String,
    /// Select camera strips and clips.
    #[arg(long,value_parser=["aim","carry","look"])]
    kind: String,
    /// Armed mesh cache and frames.
    #[arg(long, default_value = "genos-debug/soldier/a8/render")]
    work: String,
    /// Dressed mesh to pose.
    #[arg(long,default_value=SOLDIER)]
    soldier: String,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
fn numbers(kind: &str, log: &str) -> String {
    let n = |search: &str| {
        let mut s = log;
        for field in search.split('|') {
            let Some((_, rest)) = s.split_once(field) else {
                return "?";
            };
            s = rest;
        }
        s.split_whitespace()
            .next()
            .unwrap_or("?")
            .trim_end_matches([',', ')'])
    };
    match kind {
        "a7" => format!(
            "side {}, roll {}, shoulders {}, lean {}, feet {}/{} deg, width {} cm",
            n("aim_c: spine and chest side bend "),
            n("aim_c: head roll "),
            n("aim_c: shoulder line "),
            n("aim_c: torso lean "),
            n("aim_c: front foot "),
            n("rear foot out "),
            n("width ")
        ),
        "aim" => format!(
            "aim_c neck flex {} side {} twist {}, skin stretch {}, lean down {} up {}",
            n("m4 aim_c: neck flexion "),
            n("m4 aim_c: neck flexion |side bend "),
            n("m4 aim_c: neck flexion |twist "),
            n("STRETCH m4 aim_c: neck skin "),
            n("m4 aim_d: torso lean "),
            n("m4 aim_u: torso lean ")
        ),
        _ => format!(
            "idle clavicle l {}, chest right {}, vest gap {} cm over {} cm, skin {}",
            n("m4_rifle idle: worst clavicles forward l "),
            n("m4_rifle idle: chest turned "),
            n("m4_rifle idle: rifle on the vest: least gap "),
            n("m4_rifle idle: rifle on the vest: |of it over "),
            n("STRETCH m4_rifle idle, worst: neck skin ")
        ),
    }
}
pub fn aim(a: &Aim) -> Result {
    compare(&Compare {
        mesh_do: a.mesh_do.clone(),
        out: a.out.clone(),
        work: a.work.clone(),
        row: a.row.clone(),
        soldier: SOLDIER.into(),
        kind: "a7".into(),
    })
}
#[derive(Deserialize)]
struct View(String, f64, String, f64, f64, ([f64; 3], f64), usize);
pub fn compare(a: &Compare) -> Result {
    let specs: BTreeMap<String, Vec<View>> = serde_json::from_str(include_str!("views.json"))?;
    let list = &specs[&a.kind];
    let a7 = a.kind == "a7";
    let prefix = if a7 {
        String::new()
    } else {
        format!("{}_", a.kind)
    };
    let mut strips: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, v) in list.iter().enumerate() {
        strips.entry(v.6).or_default().push(i);
    }
    let gap = usize::from(a7) * 12;
    let height = 24
        + gap
        + strips
            .values()
            .map(|strip| 768 / strip.len())
            .sum::<usize>();
    let mut sheet = Sheet::new(768, height * a.row.len())?;
    let body = armed(&a.mesh_do, &a.soldier, &a.work, "m4_rifle")?;
    for (i, row) in a.row.iter().enumerate() {
        let (label, rest) = row.split_once('=').ok_or("use LABEL=CLIPS[:LOG]")?;
        let (path, log) = rest.split_once(':').unwrap_or((rest, ""));
        let mut title = label.to_string();
        if !log.is_empty() {
            title.push_str(": ");
            title.push_str(&numbers(&a.kind, &fs::read_to_string(log)?));
        }
        sheet.text(
            2,
            i * height,
            &title.chars().take(150).collect::<String>(),
            false,
        );
        let clips: Set = read(path)?;
        let mut cmds = vec![];
        let mut seen = std::collections::BTreeSet::new();
        let png = |j: usize| format!("{}/{prefix}row{i}_{j}.png", a.work);
        for (j, View(name, t, _, yaw, pitch, (center, radius), _)) in list.iter().enumerate() {
            let id = if a7 {
                name.trim_start_matches("m4_rifle_")
            } else {
                name
            };
            if seen.insert(id) {
                let c = clips
                    .clips
                    .iter()
                    .find(|c| &c.name == name)
                    .ok_or_else(|| format!("missing {name} in {path}"))?;
                let mut cmd = set(c, id);
                cmd["duration"] = json!(c.duration.max(0.01));
                cmds.push(cmd);
            }
            cmds.push(
                Camera {
                    center: *center,
                    radius: *radius,
                    size: 384,
                }
                .view(id, *t, *yaw, *pitch, &png(j)),
            );
        }
        render(
            &a.mesh_do,
            &body,
            &cmds,
            &format!("{}/cmds_{prefix}{i}.json", a.work),
        )?;
        let mut top = i * height + 24;
        for strip in strips.values() {
            let size = 768 / strip.len();
            for (k, &j) in strip.iter().enumerate() {
                sheet.paste(&png(j), k * size, top, size);
                sheet.text(k * size + 3, top + 2, &list[j].2, true);
            }
            top += size + gap;
        }
    }
    sheet.save(&a.out, None)
}
#[derive(clap::Args)]
pub struct Renders {
    /// Bound soldier.
    doc: String,
    /// Output PNG.
    sheet: String,
    /// Posed check clip commands.
    #[arg(long, default_value = "genos-debug/soldier/s3b/posed/pose_clips.json")]
    clips: String,
    /// One or more NAME:POSE:YAW:CX,CY,CZ:EXTENT.
    #[arg(long,num_args=0..)]
    views: Vec<String>,
    /// Column count.
    #[arg(long, default_value_t = 4)]
    cols: usize,
    /// Tile size.
    #[arg(long, default_value_t = 192)]
    tile: usize,
    /// Additional aim clips (empty disables).
    #[arg(long, default_value = "assets/test/anims/test_humanoid_aim.clips")]
    test_aim: String,
    /// Weapon option to hold.
    #[arg(long, default_value = "")]
    arm: String,
    /// Armed mesh cache.
    #[arg(long, default_value = "genos-debug/soldier/s3b/armed")]
    work: String,
    /// Mesh executable.
    #[arg(long,default_value=MESH)]
    mesh_do: String,
}
const FULL: [(&str, &str, i32); 8] = [
    ("rest", "rest", 35),
    ("shoulder raise 90", "pose_shoulder_raise", 35),
    ("arms overhead 127", "pose_arms_overhead", 35),
    ("elbow 140", "pose_elbow_140", 35),
    ("hip flexion 90", "pose_hip_flexion_90", 60),
    ("crouch", "pose_crouch", 60),
    ("deep squat", "pose_deep_squat", 60),
    ("head turn 60", "pose_head_turn_60", 35),
];
pub fn renders(a: &Renders) -> Result {
    let source: BTreeMap<String, Vec<Value>> = read(&a.clips)?;
    let mut cmds = vec![];
    for key in ["normal", "extreme", "production"] {
        if let Some(cs) = source.get(key) {
            cmds.extend_from_slice(cs);
        }
    }
    if !a.test_aim.is_empty() {
        for c in read::<Set>(&a.test_aim)?.clips {
            cmds.push(set(&c, &c.name));
        }
    }
    let defaults = FULL.map(|(n, p, y)| format!("{n}:{p}:{y}:0,0.9,0.05:0.95"));
    let list = if a.views.is_empty() {
        &defaults[..]
    } else {
        &a.views
    };
    let base = Path::new(&a.sheet).with_extension("").display().to_string();
    let (t, cols) = (a.tile, a.cols);
    if !(1..=8192).contains(&t) || !(1..=8192).contains(&cols) {
        return Err("tile and cols must be 1..8192".into());
    }
    let mut sheet = Sheet::new(t * cols, list.len().div_ceil(cols) * (t + 16))?;
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for (i, v) in list.iter().enumerate() {
        let parts = v.split(':').collect::<Vec<_>>();
        let &[name, pose, yaw, center, extent] = parts.as_slice() else {
            return Err(format!("invalid view {v}").into());
        };
        safe(name)?;
        let center = center
            .split(',')
            .map(str::parse)
            .collect::<std::result::Result<Vec<f64>, _>>()?;
        if center.len() != 3 {
            return Err("expected three center coordinates".into());
        }
        let png = format!("{base}_{}.png", name.replace(' ', "_"));
        let mut cmd = json!({"command":"render_view","size":t*2,"yaw":yaw.parse::<f64>()?,"pitch":8,"center":center,"extent":extent.parse::<f64>()?,"png":png});
        if pose != "rest" {
            cmd["clip"] = json!(pose);
            cmd["time"] = json!(0);
        }
        let arm = if !a.arm.is_empty() && pose.starts_with("pistol") {
            "pistol"
        } else {
            a.arm.as_str()
        };
        groups.entry(arm).or_insert_with(|| cmds.clone()).push(cmd);
        let (x, y) = (i % cols * t, i / cols * (t + 16));
        sheet.text(x + 4, y + 2, name, false);
        sheet.paste(&png, x, y + 16, t);
    }
    for (arm, batch) in groups {
        let (doc, label) = if arm.is_empty() {
            (a.doc.clone(), "bare")
        } else {
            (armed(&a.mesh_do, &a.doc, &a.work, arm)?, arm)
        };
        let path = format!("{base}_commands_{label}.json");
        render(&a.mesh_do, &doc, &batch, &path)?;
        fs::remove_file(path)?;
    }
    sheet.save(&a.sheet, None)
}
