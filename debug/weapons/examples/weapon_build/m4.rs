use super::{
    geometry::{add, check, cross, finish, length, mul, point, sub, Mesh, Surface, P},
    grooves, read, root, Result, Value,
};
use num_traits::ToPrimitive;
use std::{collections::HashSet, path::Path};

mod clearance;
mod seats;

fn rotate(mut p: P, degrees: P) -> P {
    for (i, angle) in degrees.iter().enumerate() {
        let (sin, cos) = angle.to_radians().sin_cos();
        let (a, b) = ((i + 1) % 3, (i + 2) % 3);
        (p[a], p[b]) = (p[a] * cos - p[b] * sin, p[a] * sin + p[b] * cos);
    }
    p
}
fn angles(socket: &Value) -> P {
    socket.get("rotation").map_or([0.; 3], point)
}
fn place(p: P, socket: &Value) -> P {
    add(rotate(p, angles(socket)), point(&socket["position"]))
}

struct Placed {
    label: String,
    slot: String,
    mesh: Mesh,
    points: Vec<P>,
    surface: Surface,
    samples: Vec<P>,
    up: P,
    forward: P,
}
fn sample(points: &[P], tris: &[[usize; 3]], step: f64) -> Vec<P> {
    let mut samples = points.to_vec();
    let mut state = 1_u64;
    let mut rand = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 11).to_f64().unwrap_or_default() / (1_u64 << 53).to_f64().unwrap_or_default()
    };
    for tri in tris {
        let [a, b, c] = tri.map(|i| points[i]);
        let area = length(cross(sub(b, a), sub(c, a))) * 0.5;
        let count = ((area / (step * step)).to_usize().unwrap_or_default() + 1).min(400_000);
        for _ in 0..count {
            let weight = rand().sqrt();
            let fraction = rand();
            samples.push(add(
                mul(a, 1. - weight),
                add(mul(b, weight * (1. - fraction)), mul(c, weight * fraction)),
            ));
        }
    }
    samples
}

impl Placed {
    fn new(
        label: String,
        slot: &str,
        mesh: Mesh,
        outer: &Value,
        inner: Option<&Value>,
        brk: &str,
    ) -> Self {
        let mut tilt = inner.map_or([0.; 3], angles);
        if inner.is_some() {
            match brk {
                "offset_roll" => tilt[2] += 3.,
                "offset_pitch" => tilt[0] -= 0.003_f64.to_degrees(),
                _ => (),
            }
        }
        let rot = |p| rotate(rotate(p, tilt), angles(outer));
        let points: Vec<_> = mesh
            .points
            .iter()
            .map(|&p| {
                let p = if let Some(sock) = inner {
                    add(rotate(p, tilt), point(&sock["position"]))
                } else {
                    p
                };
                place(p, outer)
            })
            .collect();
        let surface = Surface::new(
            &mut mesh
                .tris
                .iter()
                .map(|tri| tri.map(|i| points[i]))
                .collect::<Vec<_>>(),
        );
        let samples = sample(&points, &mesh.tris, 0.0008);
        Self {
            label,
            slot: slot.into(),
            mesh,
            points,
            surface,
            samples,
            up: rot([0., 1., 0.]),
            forward: rot([0., 0., 1.]),
        }
    }
    fn matching(&self, words: &[&str]) -> Vec<P> {
        self.mesh
            .parts
            .keys()
            .filter(|n| words.iter().any(|w| n.contains(w)))
            .flat_map(|n| self.mesh.ids(n))
            .map(|i| self.points[i])
            .collect()
    }
    fn nested(&self) -> bool {
        self.label.contains('/')
    }
}

pub fn run(flags: &[&str]) -> Result<()> {
    let mut repo = root();
    let mut docs = None;
    let mut weapon = "assets/weapons/m4_rifle.weapon";
    let mut file = "assets/meshes/m4_rifle.json";
    let all = "trigger,seat,collide,offset,sights,markings";
    let mut only = all;
    let mut brk = "";
    for pair in flags.chunks(2) {
        match pair {
            ["--root", dir] => repo = dir.into(),
            ["--docs", dir] => docs = Some(Path::new(dir)),
            ["--weapon", path] => weapon = path,
            ["--rifle", path] => file = path,
            ["--only", checks] => only = checks,
            ["--break", what @ ("offset_roll" | "offset_pitch" | "shared_rail")] => brk = what,
            _ => return Err("invalid M4 fit argument".into()),
        }
    }
    let checks: HashSet<_> = only.split(',').collect();
    if !checks.iter().all(|n| all.split(',').any(|s| s == *n)) {
        return Err("unknown M4 check".into());
    }
    let path = docs.map_or_else(|| repo.join(file), |dir| dir.join("m4_rifle.json"));
    let mut rifle = Mesh::load(&path)?;
    if docs.is_some() && rifle.slots.is_empty() {
        rifle.slots.clone_from(
            read(root().join("assets/source/m4/build/keys.json"))?["assets/meshes/m4_rifle.json"]
                ["slots"]
                .as_array()
                .ok_or("expected array")?,
        );
    }
    let load = |opt: &Value| -> Result<Mesh> {
        let path = Path::new(opt["mesh"]["path"].as_str().ok_or("missing mesh path")?);
        Mesh::load(&docs.map_or_else(
            || repo.join(path),
            |dir| dir.join(path.file_name().unwrap_or_default()),
        ))
    };
    let mut fails = 0;
    if checks.contains("trigger") {
        seats::trigger(&rifle, &mut fails);
    }
    let mut options = Vec::new();
    if ["seat", "collide", "offset"]
        .iter()
        .any(|c| checks.contains(c))
    {
        options = place_options(&rifle, load, brk)?;
    }
    if checks.contains("seat") {
        seats::run(&rifle, &options, &mut fails);
    }
    if checks.contains("collide") {
        clearance::collide(&rifle, &options, &mut fails);
    }
    if checks.contains("sights") || checks.contains("offset") {
        let doc = read(repo.join(weapon))?;
        let sights = doc["sights"].as_array().ok_or("no weapon sights")?;
        if checks.contains("offset") {
            clearance::offset(&rifle, &options, sights, &mut fails);
        }
        if checks.contains("sights") {
            for sight in sights {
                let slot = rifle
                    .slots
                    .iter()
                    .find(|s| s["name"] == sight["slot"])
                    .ok_or("missing sight slot")?;
                let socket = sight["socket"].as_str().ok_or("expected str")?;
                for opt in slot["options"].as_array().ok_or("expected array")? {
                    check(
                        &mut fails,
                        "sight",
                        load(opt)?.sockets.contains_key(socket),
                        format!("{} {} {socket}", sight["name"], opt["name"]),
                    );
                }
            }
        }
    }
    if checks.contains("markings") {
        grooves::run(&rifle, &repo.join(file), &mut fails)?;
    }
    finish(fails)
}

fn place_options(
    rifle: &Mesh,
    load: impl Fn(&Value) -> Result<Mesh>,
    brk: &str,
) -> Result<Vec<Placed>> {
    let mut options = Vec::new();
    for slot in &rifle.slots {
        let name = slot["name"].as_str().ok_or("expected str")?;
        let mut socket = rifle
            .sockets
            .get(name)
            .ok_or_else(|| format!("missing socket {name}"))?
            .clone();
        if brk == "shared_rail" && name == "optic_offset" {
            socket["position"] = rifle.sockets["rail_top"]["position"].clone();
        }
        for opt in slot["options"].as_array().ok_or("expected array")? {
            let label = format!("{name}={}", opt["name"].as_str().ok_or("expected str")?);
            let doc = load(opt)?;
            for inner in &doc.slots {
                let n = inner["name"].as_str().ok_or("expected str")?;
                let sock = doc.sockets.get(n).ok_or("missing mount socket")?;
                let held = inner["options"]
                    .as_array()
                    .ok_or("expected array")?
                    .iter()
                    .find(|o| o["name"] == inner["default"])
                    .ok_or("missing default sight")?;
                let nested = format!("{label}/{}", held["name"].as_str().ok_or("expected str")?);
                options.push(Placed::new(
                    nested,
                    name,
                    load(held)?,
                    &socket,
                    Some(sock),
                    brk,
                ));
            }
            options.push(Placed::new(label, name, doc, &socket, None, brk));
        }
    }
    Ok(options)
}
