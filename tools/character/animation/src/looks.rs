use crate::{
    read,
    rig::{round4, turn, Clip, Key, Rig, Set, Track},
    write, Result, SKEL,
};
use genos_character::{
    joint_limits::{axes_of, compose, decompose},
    Vec3,
};
use serde_json::json;
#[derive(clap::Args)]
pub struct Options {
    /// Source clip set.
    src: String,
    /// Five one-frame looks.
    out: String,
    /// Source clip.
    #[arg(long, default_value = "m4_rifle_idle")]
    clip: String,
    /// Sample time in seconds.
    #[arg(long, default_value_t = 0.)]
    time: f64,
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(SKEL)?;
    let doc: Set = read(&args.src)?;
    let c = doc.get(&args.clip)?;
    let p = c.pose(args.time);
    let base = p.local("neck_1") * p.local("neck_2") * p.local("head");
    let axes = axes_of(sk.bones["head"].tail - sk.head("neck_1"));
    let mut out = vec![];
    for (name, flex, twist) in [
        ("look_ahead", 0., 0.),
        ("look_left", 0., 60.),
        ("look_right", 0., -60.),
        ("look_up", -40., 0.),
        ("look_down", 45., 0.),
    ] {
        let mut q = p.clone();
        q.set(
            "neck",
            base * compose(turn(Vec3::new(flex, 0., twist)), axes),
        );
        q.r.remove("head");
        let (pose, left) = sk.split(&q);
        let mut names: Vec<_> = c.tracks.iter().map(|t| t.bone.as_str()).collect();
        print!("{name}");
        for n in ["neck_1", "neck_2", "head"] {
            if !names.contains(&n) {
                names.push(n);
            }
            let v = decompose(pose.local(n), sk.bones[n].axes());
            print!(" {n} {:+0.1}/{:+0.1}/{:+0.1}", v.flex, v.side, v.twist);
        }
        println!(" left off {:0.1}", left["neck"]);
        let tracks = names
            .into_iter()
            .map(|n| Track {
                bone: n.into(),
                keys: vec![Key {
                    time: 0.,
                    rotation: round4(pose.r[n]),
                    offset: c
                        .track(n)
                        .and_then(|t| t.keys.iter().find_map(|k| k.offset)),
                }],
            })
            .collect();
        out.push(Clip {
            name: name.into(),
            duration: 0.01,
            tracks,
            ..Clip::default()
        });
    }
    write(
        &args.out,
        &json!({"format":"genos-clip-set","version":1,"clips":out}),
    )
}
