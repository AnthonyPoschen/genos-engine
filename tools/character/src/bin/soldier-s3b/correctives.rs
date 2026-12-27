use super::{
    array, bind, export, fs, hand, json, mean, mirror, positions, read, rows, run, swap, text,
    BTreeSet, Mesh, PathBuf, Result, Value, Vec3,
};
use genos_character::{
    author::{angle, parent, rotations},
    geometry::closest,
    layer_gaps::{tris, vertex_normals, Vertices},
    skin::smooth,
    Mat3, Quat,
};
mod surface;
#[derive(clap::Args)]
pub struct Args {
    doc: PathBuf,
    out: PathBuf,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=3))]
    stage: u8,
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    #[arg(long, default_value_t = 12)]
    iterations: usize,
    #[arg(long, default_value = "genos-debug/soldier/s3b/posed/pose_clips.json")]
    clips: PathBuf,
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
}
#[derive(serde::Deserialize)]
struct Recipe(u8, String, String, String, String, f64, f64);
struct Layer {
    order: i64,
    movable: Vertices,
    faces: Vec<Vec<usize>>,
}
struct Body {
    m: Mesh,
    bones: Vec<Value>,
    skin: Vertices,
    cloth: Vertices,
    adj: Vec<Vertices>,
    layers: Vec<Layer>,
}
struct Region {
    center: Vec3,
    radius: f64,
    side: char,
}
impl Region {
    fn fade(&self, p: Vec3) -> f64 {
        let amount = 1. - smooth(0.6, 1., p.distance(self.center) / self.radius);
        let x = match self.side {
            'l' => p.x,
            'r' => -p.x,
            _ => return amount,
        };
        amount * (0.5 + x / 0.04).clamp(0., 1.)
    }
}
fn layers(doc: &Value, m: &Mesh, rigid: &Vertices, eyes: &Vertices) -> Result<Vec<Layer>> {
    let mut hidden = Vertices::new();
    let mut slots = vec![];
    for slot in array(&doc["mesh"]["slots"])? {
        let options = array(&slot["options"])?;
        let key = slot.get("active").unwrap_or(&slot["default"]);
        let active = options
            .iter()
            .find(|o| o["name"] == *key)
            .or(options.first())
            .ok_or("missing option")?;
        for h in active["hides"].as_array().into_iter().flatten() {
            hidden.extend(m.tree(text(h)?)?);
        }
        slots.push((slot, active));
    }
    let mut out = vec![];
    for (slot, active) in slots {
        let mut ids = Vertices::new();
        for p in active["parts"].as_array().into_iter().flatten() {
            ids.extend(m.tree(text(p)?)?);
        }
        if slot["name"] == "body" {
            ids = &ids - eyes;
        }
        ids = &ids - &hidden;
        let faces = m
            .faces
            .iter()
            .filter(|f| f.iter().all(|i| ids.contains(i)))
            .cloned()
            .collect();
        out.push(Layer {
            order: slot["order"].as_i64().ok_or("slot order")?,
            movable: &ids - rigid,
            faces,
        });
    }
    out.sort_by_key(|l| l.order);
    Ok(out)
}
impl Body {
    fn new(args: &Args) -> Result<Self> {
        let (mut doc, m) = export(&args.mesh_do, &args.doc)?;
        let eyes = &bind::part(&m, "eyeball_l", false)? | &bind::part(&m, "eyeball_r", false)?;
        let body = m.tree("body")?;
        let skin = &body - &eyes;
        let mut rigid = Vertices::new();
        for (p, _, desc) in bind::config()?.locks {
            rigid.extend(bind::part(&m, &p, desc)?);
        }
        let cloth = (0..m.ids.len())
            .filter(|i| !body.contains(i) && !rigid.contains(i))
            .collect();
        let adj = bind::neighbours(&m);
        let layers = layers(&doc, &m, &rigid, &eyes)?;
        let bones = std::mem::take(rows(&mut doc["mesh"]["bones"])?);
        Ok(Self {
            m,
            bones,
            skin,
            cloth,
            adj,
            layers,
        })
    }
    fn record(
        &self,
        args: &Args,
        recipe: &Recipe,
        clip: &Value,
        side: char,
        pos: &[Vec3],
    ) -> Result<Shape> {
        let Recipe(stage, key, bone, _, joint, radius, start) = recipe;
        let local = rotations(clip)?;
        let mut axis = local
            .get(bone)
            .ok_or_else(|| format!("missing driver {bone}"))?
            .to_axis_angle()
            .0;
        let mirror_name = |name: &str| if side == 'r' { swap(name) } else { name.into() };
        let driver = mirror_name(bone);
        let name = if side == 'c' {
            key.clone()
        } else {
            format!("{key}_{side}")
        };
        if side == 'r' {
            axis = -mirror(axis);
        }
        let trigger = angle(local.get(&driver).copied().unwrap_or(Quat::IDENTITY), axis);
        let inverse = parent(&self.bones, &local, &driver)?.inverse();
        let location = self
            .bones
            .iter()
            .find(|b| b["name"] == mirror_name(joint))
            .ok_or("missing joint")?;
        let region = Region {
            side,
            center: serde_json::from_value(location["position"].clone())?,
            radius: *radius,
        };
        let mut offsets = vec![Vec3::ZERO; pos.len()];
        let tuck = *stage == 3;
        if !tuck {
            self.restore(pos, &mut offsets, &region, args.iterations);
        }
        let pushes = self.separate(pos, &mut offsets, &region, tuck);
        let mut target = vec![];
        let mut big = 0_f64;
        let mut cloth = 0;
        let base = format!("before_{name}");
        let mut commands = vec![json!({"command":"checkpoint","name":base})];
        for (i, &offset) in offsets.iter().enumerate() {
            if offset.length() <= if tuck { 1e-5 } else { 2e-5 } {
                continue;
            }
            big = big.max(offset.length());
            cloth += usize::from(!self.skin.contains(&i));
            target.push((i, pos[i] + offset));
            commands.push(
                json!({"command":"select","mode":"vertex","by":"ids","vertices":[self.m.ids[i]]}),
            );
            commands.push(json!({"command":"select_move","delta":(inverse*offset).map(|x|(x*1e7).round_ties_even()/1e7)}));
        }
        let round = |x: f64| (x * 1000.).round_ties_even() / 1000.;
        commands.push(json!({"command":"add_corrective_shape","name":name,"bone":driver,"axis":axis.map(|v|(v*1e6).round_ties_even()/1e6),"trigger_deg":round(trigger),"falloff_deg":round(trigger.abs()*(1.-start)),"base":base}));
        println!("{name}: driver {driver} trigger {trigger:.1} deg; {} vertices ({cloth} cloth, {pushes} pushed), largest {:.1} mm",target.len(),big*1000.);
        Ok(Shape {
            name,
            target,
            commands,
        })
    }
}
struct Shape {
    name: String,
    target: Vec<(usize, Vec3)>,
    commands: Vec<Value>,
}
fn pose(args: &Args, m: &Mesh, clip: &Value) -> Result<Vec<Vec3>> {
    let replies = run(
        &args.mesh_do,
        &args.out,
        &[
            clip.clone(),
            json!({"command":"sample_clip","name":clip["name"],"time":0}),
        ],
        false,
    )?;
    positions(m, &replies[1])
}
pub fn execute(args: &Args) -> Result<()> {
    let recipes: Vec<Recipe> =
        serde_json::from_str(include_str!("../../../soldier_s3b/correctives.json"))?;
    let clips = read(&args.clips)?;
    let body = Body::new(args)?;
    if args.doc == args.out {
        return Err("output must differ from input".into());
    }
    fs::copy(&args.doc, &args.out)?;
    let mut targets = vec![];
    let mut commands = vec![];
    let mut checkpoints = BTreeSet::new();
    for recipe in recipes
        .iter()
        .filter(|r| r.0 == args.stage && (args.only.is_empty() || args.only.contains(&r.1)))
    {
        let clip = ["normal", "extreme"]
            .iter()
            .filter_map(|k| clips[k].as_array())
            .flatten()
            .find(|c| c["name"] == recipe.3)
            .ok_or_else(|| format!("missing pose {}", recipe.3))?;
        let pos = pose(args, &body.m, clip)?;
        for side in if recipe.2.ends_with("_l") { "lr" } else { "c" }.chars() {
            let shape = body.record(args, recipe, clip, side, &pos)?;
            checkpoints.insert(format!("before_{}", shape.name));
            targets.push((shape.name, clip, shape.target));
            commands.extend(shape.commands);
        }
    }
    if targets.is_empty() {
        return Err("no matching shapes".into());
    }
    for batch in commands.chunks(1000) {
        for reply in run(&args.mesh_do, &args.out, batch, true)? {
            if let Some(x) = reply["max_offset"].as_f64() {
                println!(
                    "recorded {}: {} vertices, largest {:.1} mm",
                    reply["name"],
                    reply["vertices"],
                    1000. * x
                );
            }
        }
    }
    for (name, clip, target) in targets {
        let after = pose(args, &body.m, clip)?;
        let error = target
            .iter()
            .map(|&(i, p)| after[i].distance(p))
            .fold(0., f64::max);
        println!(
            "check {name}: largest distance to target in {} {:.2} mm",
            clip["name"],
            error * 1000.
        );
    }
    hand::clean(&args.mesh_do, &args.out, &checkpoints)?;

    println!("out: {}", args.out.display());
    Ok(())
}
