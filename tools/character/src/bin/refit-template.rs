use clap::Parser;
use genos_character::{
    template::{moves, vector, Template},
    Quat, Result,
};
use std::{fs, path::PathBuf};
/// Transfer template changes using the placement snapshot and transform.
#[derive(Parser)]
struct Args {
    /// Body just after placement
    #[arg(long)]
    placed: PathBuf,
    /// Original template JSON
    #[arg(long)]
    old: PathBuf,
    /// New template JSON
    #[arg(long)]
    new: PathBuf,
    /// Placement translation in metres
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","0","0"])]
    at: Vec<f64>,
    /// Scale before rotation
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["1","1","1"])]
    scale: Vec<f64>,
    /// Rotation axis
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["0","1","0"])]
    axis: Vec<f64>,
    /// Angle about the placement axis
    #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
    degrees: f64,
    /// Mirror the template before placement
    #[arg(long)]
    mirror_x: bool,
    /// Scale applied after placement
    #[arg(long,num_args=3,allow_negative_numbers=true,default_values=["1","1","1"])]
    extra_scale: Vec<f64>,
    /// Body part to match
    #[arg(long)]
    part: String,
    /// Filter placed vertices by side
    #[arg(long,default_value="all",value_parser=["+x","-x","all"],allow_hyphen_values=true)]
    side: String,
    /// Prefix for numbered command files
    #[arg(long, default_value = "genos-debug/character/refit")]
    out: String,
    /// Template already applied to the body
    #[arg(long)]
    applied: Option<PathBuf>,
    /// Current body document for absolute moves
    #[arg(long)]
    body: Option<PathBuf>,
    /// Reset the named part to the new template
    #[arg(long, requires = "body")]
    absolute: Option<String>,
}
fn main() -> Result<()> {
    let a = Args::parse();
    let placed = Template::load(&a.placed)?;
    let old = Template::load(&a.old)?;
    let new = Template::load(&a.new)?;
    let applied = a.applied.as_deref().map(Template::load).transpose()?;
    let body = a.body.as_deref().map(Template::load).transpose()?;
    let mut scale = vector(&a.scale);
    if a.mirror_x {
        scale.x *= -1.;
    }
    if scale.abs().min_element() == 0. {
        return Err("zero scale".into());
    }
    let at = vector(&a.at);
    let rotation = Quat::from_axis_angle(
        vector(&a.axis).try_normalize().ok_or("zero axis")?,
        a.degrees.to_radians(),
    );
    let mut commands = vec![];
    let mut worst = 0_f64;
    let mut count = 0;
    for id in placed.part(&a.part)? {
        let point = placed.pos[&id];
        if (a.side == "+x" && point.x <= -1e-9) || (a.side == "-x" && point.x >= 1e-9) {
            continue;
        }
        let (key, d) = old.nearest(&old.ids, rotation.conjugate() * (point - at) / scale)?;
        let target = *new.pos.get(&key).ok_or("new template missing vertex")?;
        let delta = if let (Some(b), Some(name)) = (&body, &a.absolute) {
            if !b.parts.get(name).is_some_and(|p| p.contains(&id)) || !b.pos.contains_key(&id) {
                continue;
            }
            rotation * (target * scale) + at - b.pos[&id]
        } else {
            count += 1;
            worst = worst.max(d);
            let change = target
                - *applied
                    .as_ref()
                    .unwrap_or(&old)
                    .pos
                    .get(&key)
                    .ok_or("applied template missing vertex")?;
            if change.abs().max_element() < 1e-7 {
                continue;
            }
            rotation * (change * scale) * vector(&a.extra_scale)
        };
        commands.extend(moves(id, delta));
    }
    if let Some(p) = std::path::Path::new(&a.out).parent() {
        fs::create_dir_all(p)?;
    }
    for (i, chunk) in commands.chunks(900).enumerate() {
        fs::write(format!("{}_{i}.json", a.out), serde_json::to_vec(chunk)?)?;
    }
    println!(
        "{count} placed vertices, {} moved, worst match {:.3} mm",
        commands.len() / 2,
        worst * 1000.
    );
    Ok(())
}
