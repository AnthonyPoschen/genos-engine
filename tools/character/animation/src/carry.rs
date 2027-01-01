use crate::{
    place::{frame, named, v, SOCKET},
    read,
    rig::{round4, rounded, ry, Clip, Key, Pose, Rig, Track, World},
    write, Result, SKEL,
};
use genos_character::{Quat, Vec3};
use serde_json::{json, Value};
#[derive(clap::Args)]
pub struct Options {
    /// Replace the installed carry clip.
    #[arg(long)]
    write: bool,
    /// Downward muzzle pitch from aim, in degrees.
    #[arg(long, default_value_t = 24., allow_negative_numbers = true)]
    pitch: f64,
    /// Inward muzzle yaw in degrees.
    #[arg(long, default_value_t = 15., allow_negative_numbers = true)]
    yaw: f64,
    /// Stock drop from shoulder in metres.
    #[arg(long, default_value_t = 0.06, allow_negative_numbers = true)]
    drop: f64,
    /// Rifle document with `grip_r` and `foregrip_l` sockets.
    #[arg(long, default_value = "assets/meshes/m4_rifle.json")]
    rifle: String,
    /// Character socket x,y,z,rx,ry,rz in metres and degrees.
    #[arg(long,default_value=SOCKET,allow_hyphen_values=true)]
    weapon_socket: String,
    /// Shared skeleton.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
    /// Clip directory without --write.
    #[arg(long, default_value = "genos-debug/soldier/a2/clips")]
    out: String,
}
const UPPER: [&str; 17] = [
    "spine",
    "chest",
    "neck",
    "head",
    "clavicle_l",
    "clavicle_r",
    "upper_arm_l",
    "upper_arm_r",
    "upper_arm_twist_l",
    "upper_arm_twist_r",
    "forearm_l",
    "forearm_r",
    "forearm_twist_l",
    "forearm_twist_r",
    "hand_l",
    "hand_r",
    "weapon",
];
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn arm(sk: &Rig, w: &World, p: &mut Pose, s: &str, target: Vec3, hand: Quat) {
    let [ua, fa, hd] = ["upper_arm", "forearm", "hand"].map(|n| format!("{n}_{s}"));
    let [a, b, c] = [&ua, &fa, &hd].map(|n| w[n].point(sk.head(n)));
    let l = b.distance(a);
    let m = c.distance(b);
    let d = target.distance(a).min(l + m - 1e-5);
    let axis = (target - a).normalize();
    let pole = (b - a - axis * (b - a).dot(axis)).normalize();
    let x = (l * l - m * m + d * d) / (2. * d);
    let elbow = a + axis * x + pole * (l * l - x * x).max(0.).sqrt();
    let upper = Quat::from_rotation_arc((b - a).normalize(), (elbow - a).normalize()) * w[&ua].r;
    let initial = upper * w[&ua].r.inverse() * w[&fa].r;
    let lower = Quat::from_rotation_arc(
        initial * (sk.head(&hd) - sk.head(&fa)).normalize(),
        (target - elbow).normalize(),
    ) * initial;
    p.set(&ua, w[&format!("clavicle_{s}")].r.inverse() * upper);
    p.set(&fa, upper.inverse() * lower);
    p.set(&hd, lower.inverse() * hand);
}
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let path = "assets/anims/humanoid_locomotion.clips";
    let mut doc: Value = read(path)?;
    let clips = doc["clips"].as_array_mut().ok_or("missing clips")?;
    let aim: Clip = serde_json::from_value(
        clips
            .iter()
            .find(|c| c["name"] == "aim_idle")
            .ok_or("missing aim_idle")?
            .clone(),
    )?;
    let mut p = aim.pose(0.);
    let w = sk.pose(&p);
    let socket = frame(&args.weapon_socket)?;
    let rifle: Value = read(&args.rifle)?;
    let pos = |n: &str| v(&named(&rifle["sockets"], n)?["position"]);
    let grip = pos("grip_r")?;
    let fore = socket.point(pos("foregrip_l")? - grip);
    let aim_miss = w["weapon"]
        .point(fore)
        .distance(w["hand_l"].point(sk.head("hand_l")));
    let stock = w["weapon"].point(socket.point(Vec3::new(0., 0.07, -0.30)));
    let q = ry(args.yaw)
        * Quat::from_axis_angle(w["weapon"].r * socket.r * Vec3::X, args.pitch.to_radians());
    let moved = |pt: Vec3| q * (pt - stock) + stock - args.drop * Vec3::Y;
    let right = moved(w["hand_r"].point(sk.head("hand_r")));
    let left = moved(w["weapon"].point(fore));
    arm(&sk, &w, &mut p, "r", right, q * w["hand_r"].r);
    arm(&sk, &w, &mut p, "l", left, q * w["hand_l"].r);
    let new = sk.pose(&p);
    let mr = new["hand_r"].point(sk.head("hand_r")).distance(right);
    let ml = new["hand_l"]
        .point(sk.head("hand_l"))
        .distance(new["weapon"].point(fore));
    let forward = new["weapon"].r * socket.r * Vec3::Z;
    let muzzle =
        new["weapon"].point(socket.point(pos("muzzle").unwrap_or(grip + 0.5 * Vec3::Z) - grip));
    println!(
        "aim_idle: left wrist {:0.2} cm from foregrip_l",
        aim_miss * 100.
    );
    println!(
        "carry: right wrist {:0.2} cm from its target, left wrist {:0.2} cm from foregrip_l",
        mr * 100.,
        ml * 100.
    );
    println!(
        "carry: rifle {:0.1} deg below level, {:0.1} deg yaw (+ left), muzzle at {:?}",
        (-forward.y).asin().to_degrees(),
        forward.x.atan2(forward.z).to_degrees(),
        muzzle.map(|x| rounded(x, 1e3)).to_array()
    );
    let mut tracks: Vec<Track> = vec![];
    for n in aim.tracks.iter().map(|t| t.bone.as_str()).chain(UPPER) {
        if !UPPER.contains(&n) || !p.r.contains_key(n) || tracks.iter().any(|t| t.bone == n) {
            continue;
        }
        let k = Key {
            time: 0.,
            rotation: round4(p.r[n]),
            offset: (p.offset(n) != Vec3::ZERO).then(|| p.offset(n).map(|x| rounded(x, 1e5))),
        };
        tracks.push(Track {
            bone: n.into(),
            keys: vec![k, Key { time: 1., ..k }],
        });
    }
    clips.retain(|c| c["name"] != "carry");
    clips.push(json!({"name":"carry","duration":1.,"tracks":tracks}));
    write(
        if args.write {
            path.into()
        } else {
            format!("{}/humanoid_locomotion.clips", args.out)
        },
        &doc,
    )
}
