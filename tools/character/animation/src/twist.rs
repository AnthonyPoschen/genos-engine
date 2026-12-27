use crate::{
    read,
    rig::{Rig, Set},
    Result, SKEL,
};
use genos_character::{Quat, Vec3};
#[derive(clap::Args)]
pub struct Options {
    /// Baked clip set.
    baked: String,
    /// Comma-separated clip names.
    #[arg(long, default_value = "aim_grid,fire,reload", value_delimiter = ',')]
    clips: Vec<String>,
    /// Rest skeleton.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
}
fn twist(q: Quat, axis: Vec3) -> f64 {
    (2. * q.xyz().dot(axis.normalize()).atan2(q.w).to_degrees() + 180.).rem_euclid(360.) - 180.
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let pelvis = sk.head("spine") - sk.head("pelvis");
    let spine = sk.head("chest") - sk.head("spine");
    let chest = sk.head("neck") - sk.head("chest");
    let names = [
        "pel/root",
        "spn/pel",
        "chs/spn",
        "chs/pel",
        "chs/root",
        "waist@spn",
    ];
    println!(
        "{:16} {} | euler y: pelvis spine chest",
        "pose",
        names.map(|n| format!("{n:>9}")).join(" ")
    );
    for mut c in read::<Set>(&args.baked)?.clips {
        if !args.clips.contains(&c.name) {
            continue;
        }
        sk.convert(&mut c, false);
        let mut worst = [(0_f64, 0); 6];
        let keys = &c.track("chest").ok_or("missing chest track")?.keys;
        for (i, k) in keys.iter().enumerate() {
            let p = c.pose(k.time);
            let [a, b, d] = ["pelvis", "spine", "chest"].map(|n| p.local(n));
            let row = [
                twist(a, pelvis),
                twist(b, spine),
                twist(d, chest),
                twist(b * d, chest),
                twist(a * b * d, chest),
                twist(b * d, spine),
            ];
            for (x, value) in worst.iter_mut().zip(row) {
                if value.abs() > x.0.abs() {
                    *x = (value, i);
                }
            }
            if keys.len() <= 12 || i % (keys.len() / 6) == 0 {
                println!(
                    "{:16} {} | {}",
                    format!("{}@{i:03}", c.name),
                    row.map(|v| format!("{v:+9.1}")).join(" "),
                    ["pelvis", "spine", "chest"]
                        .map(|n| format!("{:+6.1}", p.r.get(n).copied().unwrap_or_default().y))
                        .join(" ")
                );
            }
        }
        println!(
            "{} worst: {}",
            c.name,
            names
                .iter()
                .zip(worst)
                .map(|(n, (v, i))| format!("{n} {v:+0.1}@{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(())
}
