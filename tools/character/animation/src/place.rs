use crate::{
    read,
    rig::{rot, rounded, Frame},
    write, Result,
};
use genos_character::Vec3;
use serde_json::{json, Value};
pub const SOCKET: &str = "-0.609728,0.940439,0.131846,27.458,31.422,-3.877";
#[derive(clap::Args)]
pub struct Options {
    /// Weapon document with a `grip_r` socket.
    pub rifle: String,
    /// Transformed mesh JSON for import.
    pub out: String,
    /// Character socket x,y,z,rx,ry,rz in metres and degrees.
    #[arg(long,default_value=SOCKET,allow_hyphen_values=true)]
    pub weapon_socket: String,
    /// Place the named slot's default option instead.
    #[arg(long)]
    pub attachment: Option<String>,
}
pub fn frame(text: &str) -> Result<Frame> {
    let nums = text
        .split(',')
        .map(str::parse)
        .collect::<std::result::Result<Vec<f64>, _>>()?;
    if nums.len() != 6 {
        return Err("expected x,y,z,rx,ry,rz".into());
    }
    Ok(Frame {
        t: Vec3::from_slice(&nums),
        r: rot(Vec3::from_slice(&nums[3..])),
    })
}
pub fn named<'a>(list: &'a Value, n: &str) -> Result<&'a Value> {
    list.as_array()
        .and_then(|items| items.iter().find(|v| v["name"] == n))
        .ok_or_else(|| format!("missing {n}").into())
}
pub fn v(v: &Value) -> Result<Vec3> {
    Ok(serde_json::from_value(v.clone())?)
}
pub fn run(args: &Options) -> Result {
    let mut doc: Value = read(&args.rifle)?;
    let socket = frame(&args.weapon_socket)?;
    let grip = named(&doc["sockets"], "grip_r")?;
    let r = socket.r * rot(grip.get("rotation").map(v).transpose()?.unwrap_or_default()).inverse();
    let origin = v(&grip["position"])?;
    let mut shift = Vec3::ZERO;
    if let Some(n) = &args.attachment {
        let slot = named(&doc["mesh"]["slots"], n)?;
        let option = named(
            &slot["options"],
            slot["default"].as_str().ok_or("missing slot default")?,
        )?;
        shift = v(&named(&doc["sockets"], n)?["position"])?;
        doc = read(option["mesh"]["path"].as_str().ok_or("missing mesh path")?)?;
    }
    let mesh = &mut doc["mesh"];
    for p in mesh["vertices"].as_array_mut().ok_or("missing vertices")? {
        let point = v(&json!([p[1], p[2], p[3]]))?;
        let q = socket.t + (r * (point + shift - origin)).map(|x| rounded(x, 1e6));
        *p = json!([p[0], q.x, q.y, q.z]);
    }
    for k in ["bones", "weights", "slots"] {
        mesh[k] = json!([]);
    }
    for k in ["sockets", "skeleton", "anim", "clip_sets", "actions"] {
        doc.as_object_mut().ok_or("missing document")?.remove(k);
    }
    write(&args.out, &doc)
}
