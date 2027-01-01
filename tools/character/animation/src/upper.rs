use crate::{
    body::{
        clip_from, fix_gimbal, look, neck, times, unwrap_track, yaw, Frames, Layer, Reload, Weapon,
        PISTOL_SUPPORT, SUPPORT, UPPER,
    },
    read,
    rig::{
        euler, rot, round4, rounded, rx, ry, rz, smooth, Clip, Frame, Key, Pose, Rig, Set, Track,
        World, SIDES,
    },
    write, Result, SKEL,
};
use genos_character::{Quat, Vec3};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};
mod grid;
mod measure;
mod solve;
use grid::{key_past, Grid, GRID, LEGS};
use measure::{
    clavicles, clearance, direction, excessive, fold, head, neck_rom, past, stance, twists,
    violations, wrap, Kit, Skin, AIM_POLE, BUTT, EYE, LEFT,
};
use solve::{fit, place, Solution};
#[derive(clap::Args)]
pub struct Probe {
    /// Layer providing the shoulder pocket.
    #[arg(long,default_value="carrier",value_parser=["body","coat","carrier"])]
    wear: String,
    /// Comma-separated grid clip names.
    #[arg(long, default_value = "aim_d,aim_u", value_delimiter = ',')]
    rows: Vec<String>,
    /// Bound mesh for shoulder clearance.
    #[arg(long, default_value = "genos-debug/soldier/skel3/bound_skel2.gmesh")]
    skin: String,
    /// Working directory.
    #[arg(long, default_value = "genos-debug/soldier/skel3/probe_work")]
    out: String,
    /// Override a numeric tuning constant as NAME=VALUE (repeatable).
    #[arg(long)]
    set: Vec<String>,
    /// Skip shoulder skin evaluation.
    #[arg(long)]
    no_skin: bool,
}
#[derive(clap::Args)]
pub struct GridOptions {
    /// Layer providing the shoulder pocket.
    #[arg(long,value_parser=["body","coat","carrier"])]
    wear: String,
    /// Comma-separated non-centre grid clip names.
    #[arg(long, value_delimiter = ',', required = true)]
    rows: Vec<String>,
    /// Bound mesh for shoulder clearance.
    #[arg(long, default_value = "genos-debug/soldier/skel4/bound_skel2.gmesh")]
    skin: String,
    /// Working directory and clip destination.
    #[arg(long, default_value = "genos-debug/soldier/skel4/grid_rows")]
    out: String,
    /// Replace selected rows in the installed sets.
    #[arg(long)]
    write: bool,
}
struct Context {
    sk: Rig,
    rifle: Weapon,
    wear: String,
    skin: Skin,
    kit: Kit,
    cfg: BTreeMap<String, f64>,
}
impl Context {
    fn pocket(&self) -> Vec3 {
        match self.wear.as_str() {
            "carrier" => Vec3::new(-0.1049, 1.4343, 0.1656),
            "coat" => Vec3::new(-0.1102, 1.4338, 0.1542),
            _ => Vec3::new(-0.1105, 1.4323, 0.1518),
        }
    }
    fn load(wear: &str, sk: Rig, rifle: Weapon, skin: Skin, overrides: &[String]) -> Result<Self> {
        let mut cfg: BTreeMap<String, f64> =
            serde_json::from_str(include_str!("upper/tuning.json"))?;
        for opt in overrides {
            let (n, val) = opt.split_once('=').ok_or("expected NAME=VALUE")?;
            let v = val.parse::<f64>()?;
            let valid = match n {
                "NECK_FLEX_MAX" | "NECK_SIDE_MAX" | "NECK_TWIST_MAX" | "AIM_CLAVICLE_FWD"
                | "STEEP_CLAVICLE_FWD" => v >= 0.5,
                "CANT_MAX"
                | "STEEP_CANT"
                | "INBOARD"
                | "BUTT_UP"
                | "STEEP_BUTT_UP"
                | "AIM_CLAVICLE_UP"
                | "STEEP_CLAVICLE_UP"
                | "NECK_CURVE_MAX"
                | "NECK_CURVE_SIDE_MAX"
                | "FOOT_PIVOT_MAX" => v >= 0.,
                "HEAD_FACE" | "FACE_YAW_BAND" => v > 0.,
                "BLADE" => v <= 25.,
                "STEEP_EYE_Z_MIN" => v <= -0.06,
                _ => true,
            };
            if !valid || !v.is_finite() {
                return Err(format!("invalid tuning value {opt}").into());
            }
            *cfg.get_mut(n)
                .ok_or_else(|| format!("unknown tuning constant {n}"))? = v;
        }
        Ok(Self {
            sk,
            rifle,
            wear: wear.into(),
            skin,
            kit: serde_json::from_str(include_str!("upper/kit.json"))?,
            cfg,
        })
    }
    #[expect(
        clippy::many_single_char_names,
        reason = "Local vectors, angles and interpolation parameters in the pose equations"
    )]
    fn inspect(&self, name: &str, w: &World, y: f64, p: f64) {
        let sk = &self.sk;
        let f = self.rifle.frame(w);
        let bore = f.r * Vec3::Z;
        let err = bore.angle_between(direction(y, p)).to_degrees();
        let q = f.inverse().point(w["clavicle_r"].point(self.pocket()));
        let miss = q.distance(Vec3::new(0., q.y.clamp(-0.066, 0.065), BUTT.z));
        let eye = w["head"].point(EYE);
        let v = eye - f.point(Vec3::Y * self.cfg["SIGHT_Y"]);
        let dist = (v - bore * v.dot(bore)).length();
        let st = stance(sk, w, y);
        let n = neck_rom(sk, w);
        println!("{name}: pocket {q:0.3} m, bore {err:0.2} deg, eye {:0.2} cm, butt {:0.2} cm, fold {:+0.1}, lean {:+0.1}, roll {:+0.1}, neck {:+0.1}, past {:?}, shoulder {:0.3}, back {:0.3}",dist*100.,miss*100.,fold(w),st.lean,st.roll,n.x,violations(sk,w),self.skin.shoulder(w),self.skin.hump(w));
    }
}
impl Solution {
    fn print(&self, name: &str) {
        println!("{name}: face yaw {:+0.1} pitch {:+0.1}, curve {:?}, butt {:0.2} cm, cheek {:+0.2} cm, wrists {:0.1}/{:0.1}, eye z {:0.4}, butt up {:0.4}, x {:?}",self.face[0],self.face[1],&self.x[12..],self.miss*100.,self.cheek*100.,self.hands[2],self.hands[3],self.x[8],-self.x[9],self.x);
    }
}
pub fn probe(a: &Probe) -> Result {
    let (ctx, sol) = setup(
        &a.wear,
        (!a.no_skin).then_some(a.skin.as_str()),
        &format!("{}/work", a.out),
        &a.set,
        false,
    )?;
    for name in &a.rows {
        let (_, y, p) = row(name)?;
        let (_, w) = Grid {
            ctx: &ctx,
            center: &sol.pose,
            start: Some(&sol.x),
        }
        .row(name, y, p);
        ctx.inspect(name, &w, y, p);
    }
    Ok(())
}
fn row(name: &str) -> Result<(&'static str, f64, f64)> {
    GRID.into_iter()
        .find(|(n, _, _)| *n == name)
        .ok_or_else(|| format!("unknown grid row {name}").into())
}
fn setup(
    wear: &str,
    bound: Option<&str>,
    out: &str,
    overrides: &[String],
    merge: bool,
) -> Result<(Context, Solution)> {
    let sk = Rig::load(SKEL)?;
    let path = "assets/meshes/m4_rifle.json";
    let mut rifle = Weapon::load(path)?;
    rifle.fit_foregrip(path)?;
    let skin = Skin::load(
        "assets/source/soldier/body_cage.gmesh",
        bound,
        "target/release/examples/mesh_do",
        out,
    )?;
    let ctx = Context::load(wear, sk, rifle, skin, overrides)?;
    let mut clips: Set = read("assets/anims/humanoid_locomotion.clips")?;
    if merge {
        for c in &mut clips.clips {
            ctx.sk.convert(c, false);
        }
    }
    let sol = ctx.center(
        clips.get("aim_idle")?,
        clips.get("idle")?.pose(0.).local("weapon"),
    );
    sol.print("aim_c");
    ctx.inspect("aim_c", &sol.pose.world(&ctx.sk), 0., 0.);
    Ok((ctx, sol))
}
pub fn rows(a: &GridOptions) -> Result {
    let (ctx, sol) = setup(
        &a.wear,
        Some(&a.skin),
        &format!("{}/{}", a.out, a.wear),
        &[],
        true,
    )?;
    let file = format!(
        "humanoid_{}.clips",
        if a.wear == "body" { "aim" } else { &a.wear }
    );
    let mut doc: Value = read(format!("assets/anims/{file}"))?;
    for name in &a.rows {
        let (_, y, p) = row(name)?;
        if name == "aim_c" {
            return Err("grid-rows accepts the eight offset poses".into());
        }
        let (mut clip, w) = Grid {
            ctx: &ctx,
            center: &sol.pose,
            start: Some(&sol.x),
        }
        .row(name, y, p);
        ctx.inspect(name, &w, y, p);
        let legs: BTreeMap<_, _> = LEGS
            .iter()
            .map(|n| (n, key_past(&ctx.sk, &clip, n)))
            .filter(|(_, e)| *e > 0.)
            .collect();
        let loss = ctx.sk.convert(&mut clip, true);
        clip.extra.insert("model_space".into(), json!(["chest"]));
        crate::clipsets::hold(&ctx.sk, &mut clip);
        println!("{name}: leg keys past limits {legs:?}, left off {loss:?}");
        let old = doc["clips"]
            .as_array_mut()
            .ok_or("missing clips")?
            .iter_mut()
            .find(|c| c["name"] == *name)
            .ok_or("missing grid row")?;
        *old = json!(clip);
    }
    let dir = if a.write { "assets/anims" } else { &a.out };
    write(format!("{dir}/{file}"), &doc)
}
pub(super) fn aim_pole() -> Vec3 {
    AIM_POLE
}
mod gates;
mod pose;
use gates::Gates;
use pose::{
    composed, constant, down, fire, fit_pistol, indexed, mix, pistol, preview, regrip, relaxed,
    side_carry, stance_clip, PISTOL_POLES, PISTOL_SIGHT,
};
#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent command switches for fitting, diagnostics and writing"
)]
pub struct Options {
    /// Write the selected production clip sets under assets/anims.
    #[arg(long)]
    write: bool,
    /// Working directory, previews and clips without --write.
    #[arg(long, default_value = "genos-debug/soldier/a3/clips")]
    out: String,
    /// Rifle socket document.
    #[arg(long, default_value = "assets/meshes/m4_rifle.json")]
    rifle: String,
    /// Pistol socket document.
    #[arg(long, default_value = "assets/meshes/pistol.json")]
    pistol: String,
    /// Body cage for cheek and stock clearance.
    #[arg(long, default_value = "assets/source/soldier/body_cage.gmesh")]
    body: String,
    /// Mesh command executable.
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: String,
    /// Shared skeleton.
    #[arg(long,default_value=SKEL)]
    skeleton: String,
    /// Bound skin for shoulder checks (reports unavailable if absent).
    #[arg(long, default_value = "genos-debug/soldier/a3/render/bound.gmesh")]
    skin: String,
    /// Fit the pistol grip angle and print it without writing clips.
    #[arg(long)]
    fit_pistol_grip: bool,
    /// Fit the support-hand turn and print it without writing clips.
    #[arg(long)]
    fit_pistol_support: bool,
    /// Outermost layer supplying the shoulder pocket.
    #[arg(long,default_value="body",value_parser=["body","coat","carrier"])]
    wear: String,
    /// Print the solved arm and hand positions (also `A3_DEBUG`).
    #[arg(long,env="A3_DEBUG",value_parser=clap::builder::BoolishValueParser::new(),default_missing_value="true",num_args=0..=1)]
    debug: bool,
}
fn save(folder: &str, sk: &Rig, name: &str, clips: &[Clip]) -> Result {
    let file = format!("humanoid_{name}.clips");
    write(
        format!("{folder}/{file}"),
        &json!({"format":"genos-clip-set","version":1,"key":crate::key(&format!("assets/anims/{file}"))?,"skeleton":{"path":SKEL,"key":sk.key},"clips":clips}),
    )
}
fn preview_pose(sk: &Rig, name: &str, p: &Layer) -> Clip {
    preview(sk, name, &vec![(0., p.clone())])
}
fn debug_arms(sk: &Rig, p: &Layer, n: &str) {
    let w = p.world(sk);
    let chest = w["chest"].inverse();
    for b in [
        "upper_arm_r",
        "forearm_r",
        "hand_r",
        "upper_arm_l",
        "forearm_l",
        "hand_l",
    ] {
        println!("{n} {b}: {:0.3}", chest.point(head(sk, &w, b)));
    }
}
fn guard(c: &Clip) -> Result<Value> {
    let keys = &c.track("pelvis").ok_or("missing pelvis")?.keys;
    Ok(json!(&keys[..keys.len().min(3)]))
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this pose solve together"
)]
pub fn run(args: &Options) -> Result {
    let sk = Rig::load(&args.skeleton)?;
    let mut rifle = Weapon::load(&args.rifle)?;
    if let Some(n) = rifle.fit_foregrip(&args.rifle)? {
        println!("rifle: {n} foregrip at {:0.4}", rifle.sockets["foregrip_l"]);
    }
    let skin = Skin::load(
        &args.body,
        std::path::Path::new(&args.skin)
            .exists()
            .then_some(args.skin.as_str()),
        &args.mesh_do,
        &format!("{}/work", args.out),
    )?;
    let ctx = Context::load(&args.wear, sk, rifle, skin, &[])?;
    let sk = &ctx.sk;
    let rifle = &ctx.rifle;
    let mut loco: Set = read("assets/anims/humanoid_locomotion.clips")?;
    let idle = loco.get("idle")?;
    let source = loco.get("aim_idle")?;
    let key = idle.pose(0.).local("weapon");
    let guard_file = format!("{}/aim_idle_pelvis.json", args.out);
    if read::<Value>(&guard_file).ok() == Some(guard(source)?) {
        return Err("aim_idle already has the hip bend, run locomotion --write first".into());
    }
    let square = loco
        .get("aim_idle_square")
        .map_err(|_| "missing aim_idle_square, run locomotion --write first")?;
    let mut gates = Gates::default();
    let sol = ctx.center(source, key);
    sol.print("aim_c");
    gates.center(&ctx, &sol);
    let aim = &sol.pose;
    let center = aim.world(sk);
    let base = Layer::new(idle.pose(0.), key);
    let (carry, hands, _) = ctx.carry(&base, false);
    gates.carry(&ctx, &carry, hands, false);
    let (crouch, hands, key_c) =
        ctx.carry(&Layer::new(loco.get("crouch_idle")?.pose(0.), key), true);
    gates.carry(&ctx, &crouch, hands, true);
    if args.debug {
        debug_arms(sk, aim, "aim");
        debug_arms(sk, &carry, "carry");
    }
    let mut previews = vec![
        preview_pose(sk, "aim_c", aim),
        preview_pose(sk, "carry", &carry),
        preview_pose(sk, "carry_crouch", &crouch),
    ];
    let mut grid = vec![];
    for (name, y, p) in GRID {
        let (clip, w) = Grid {
            ctx: &ctx,
            center: aim,
            start: Some(&sol.x),
        }
        .row(name, y, p);
        gates.row(&ctx, &center, name, &w, y, p);
        if matches!(name, "aim_ul" | "aim_dr" | "aim_d") {
            previews.push(preview_pose(sk, name, &composed(sk, aim, &grid[0], &clip)));
        }
        grid.push(clip);
    }
    let (shot, fire_frames) = fire(sk, aim, false);
    let mut recipe = Reload::rifle(rifle, &args.wear);
    recipe.hz = 360;
    recipe.pole[1] = sol.pole;
    if args.wear == "carrier" {
        recipe.workspace.t.x -= 0.015;
    }
    let (reload, pouch, miss, reload_frames) = recipe.solve(sk, aim, rifle);
    gates.test(
        pouch <= 0.01 && miss < 0.01,
        format!(
            "reload: pouch {:0.2} cm, hands {:0.2} cm",
            100. * pouch,
            100. * miss
        ),
    );
    gates.motion(&ctx, "fire", &fire_frames);
    gates.motion(&ctx, "reload", &reload_frames);
    previews.push(preview(sk, "fire", &fire_frames));
    previews.push(preview(sk, "reload_rifle", &reload_frames));
    let rest = relaxed(sk, &base);
    let mut posed = vec![
        stance_clip(sk, source, aim, "aim_idle", true),
        constant("carry", &carry),
    ];
    let mut flat = carry.clone();
    flat.turns.remove("spine");
    posed.push(constant("carry_aim", &flat));
    let mut low = constant("carry_crouch", &crouch);
    for tr in &mut low.tracks {
        if tr.bone == "chest" {
            for k in &mut tr.keys {
                k.rotation = round4(euler(key_c));
            }
        }
    }
    posed.extend([low, regrip(sk, &rest, &carry)]);
    let mut dirs: Set = read("assets/anims/humanoid_directional.clips")?;
    let mut walks = vec![];
    let mut worst = Vec3::ZERO;
    for c in &mut dirs.clips {
        if !c.name.starts_with("aim_walk_") {
            continue;
        }
        walks.push(c.name.clone());
        *c = stance_clip(sk, c, aim, &c.name, false);
        for k in &c.track("pelvis").ok_or("missing pelvis")?.keys {
            let mut w = sk.pose(&c.pose(k.time));
            if let Some(f) = w.get_mut("chest") {
                f.r = aim.chest;
            }
            worst = worst.max(Vec3::from_array(twists(sk, &w)).abs());
        }
    }
    if walks.is_empty() {
        return Err("no aim walks, run locomotion --write first".into());
    }
    gates.twist("aim_walk", worst.to_array());
    let folder = if args.write {
        "assets/anims"
    } else {
        &args.out
    };
    if args.wear != "body" {
        posed.extend(grid);
        posed.extend([shot, reload]);
        save(folder, sk, &args.wear, &posed)?;
        write(
            format!("{}/preview_{}.clips", args.out, args.wear),
            &json!({"format":"genos-clip-set","version":1,"clips":previews}),
        )?;
        return gates.finish();
    }
    let pa_base = ctx.stance_base(square, key, Some(0.));
    let gun = Weapon::load(&args.pistol)?;
    if args.fit_pistol_support || args.fit_pistol_grip {
        return fit_pistol(sk, &pa_base, &base, &gun, args.fit_pistol_support);
    }
    let source_set =
        |name: &str| read::<Set>(format!("assets/test/anims/test_humanoid_{name}.clips"));
    let th = source_set("hands")?;
    let tr = source_set("rifle")?;
    let tp = source_set("pistol")?;
    let hands = ["relaxed_l", "relaxed_r", "fist_l", "fist_r"]
        .map(|n| th.get(n).cloned())
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let support = tr.get("support_l")?;
    let m4 = [
        indexed(sk, &carry, rifle, tr.get("grip_r")?.clone()),
        support.clone(),
    ];
    let pa = author_pistol(
        &ctx,
        &gun,
        &base,
        &pa_base,
        &rest,
        &tp,
        square,
        &dirs,
        &walks,
        &mut previews,
        &mut gates,
        &mut posed,
        args.debug,
    )?;
    loco.clips.retain(|c| {
        !matches!(
            c.name.as_str(),
            "aim_idle"
                | "aim_idle_square"
                | "carry"
                | "carry_aim"
                | "carry_crouch"
                | "regrip"
                | "side_carry"
        )
    });
    if args.write {
        write(guard_file, &guard(&posed[0])?)?;
    }
    loco.clips.extend(posed);
    save(folder, sk, "locomotion", &loco.clips)?;
    save(folder, sk, "directional", &dirs.clips)?;
    save(folder, sk, "aim", &grid)?;
    save(folder, sk, "combat", &[shot, reload])?;
    save(folder, sk, "hands", &hands)?;
    save(folder, sk, "m4", &m4)?;
    for (n, s) in [("m4_vertical", 0.85), ("m4_angled", 0.35)] {
        save(folder, sk, n, &[mix(support, th.get("fist_l")?, s)])?;
    }
    save(folder, sk, "pistol", &pa)?;
    write(
        format!("{}/preview.clips", args.out),
        &json!({"format":"genos-clip-set","version":1,"clips":previews}),
    )?;
    gates.finish()
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "The pistol uses the same skin, poses and output sets as the rifle"
)]
fn author_pistol(
    ctx: &Context,
    gun: &Weapon,
    base: &Layer,
    pa_base: &Layer,
    rest: &Layer,
    tp: &Set,
    square: &Clip,
    dirs: &Set,
    walks: &[String],
    previews: &mut Vec<Clip>,
    gates: &mut Gates,
    posed: &mut Vec<Clip>,
    debug: bool,
) -> Result<Vec<Clip>> {
    let sk = &ctx.sk;
    let support = rot(PISTOL_SUPPORT);
    let (aim, a) = pistol(sk, pa_base, gun, support, true);
    let (carry, c) = pistol(sk, base, gun, support, false);
    if debug {
        debug_arms(sk, &aim, "pistol aim");
    }
    let w = aim.world(sk);
    let frame = gun.frame(&w);
    let eye = frame.inverse().point(w["head"].point(EYE)) - PISTOL_SIGHT;
    let [r, l] = ["hand_r", "hand_l"].map(|n| frame.inverse().point(head(sk, &w, n)));
    gates.test(
        eye.x.hypot(eye.y) < 0.01 && r.distance(l) <= 0.14 && l.y < -0.05,
        format!("pistol aim: eye {eye:0.3}, hands {r:0.3} {l:0.3}"),
    );
    gates.test(
        a[0].max(a[1]).max(c[0]).max(c[1]) < 0.01 && a[2].max(c[2]) <= 45.,
        format!("pistol wrists: aim {a:0.3?}, carry {c:0.3?}"),
    );
    let (side, miss, bend) = side_carry(sk, base, gun);
    let sw = side.world(sk);
    let angle = down(gun.frame(&sw).r);
    let margin = clearance(sk, &sw, &ctx.kit, "r", false).0;
    gates.test(angle>=55.&&miss<0.005&&bend<=45.&&margin>=0.,format!("side_carry: muzzle {angle:0.1}, miss {miss:0.3}, bend {bend:0.1}, clearance {margin:0.3}"));
    posed.push(constant("side_carry", &side));
    for (n, p) in [
        ("pistol_aim", &aim),
        ("pistol_carry", &carry),
        ("side_carry", &side),
    ] {
        previews.push(preview_pose(sk, n, p));
    }
    let mut clips = vec![
        indexed(sk, &carry, gun, tp.get("grip_r")?.clone()),
        tp.get("support_l")?.clone(),
        constant("carry", &carry),
        constant("carry_aim", &carry),
        regrip(sk, rest, &carry),
        stance_clip(sk, square, &aim, "aim_idle", true),
    ];
    for (name, y, p) in GRID {
        let (clip, w) = Grid {
            ctx,
            center: &aim,
            start: None,
        }
        .row(name, y, p);
        gates.twist(&format!("pistol {name}"), twists(sk, &w));
        clips.push(clip);
    }
    let (shot, frames) = fire(sk, &aim, true);
    clips.push(shot);
    if let Some(f) = previews.iter_mut().find(|c| c.name == "fire") {
        let mut both = fire(sk, &Layer::aim(sk, &posed[0]), false).1;
        both.extend(frames);
        *f = preview(sk, "fire", &both);
    }
    for c in &dirs.clips {
        let name = format!("aim_{}", c.name);
        if walks.contains(&name) {
            clips.push(stance_clip(sk, c, &aim, &name, false));
        }
    }
    let ws = Frame {
        r: frame.r * rx(-10.) * rz(-25.),
        t: frame.t + w["chest"].r * Vec3::new(0., -0.10, -0.24),
    };
    let recipe = Reload {
        workspace: w["chest"].inverse().then(ws),
        pole: PISTOL_POLES,
        mag: Vec3::new(0., -0.128, -0.066),
        seat: Vec3::new(0.03, -0.02, 0.),
        strip: Vec3::new(0.14, -0.14, 0.04),
        support,
        scale: 0.8,
        hz: 120,
    };
    let (reload, pouch, miss, frames) = recipe.solve(sk, &aim, gun);
    gates.test(
        pouch <= 0.01 && miss < 0.01,
        format!("pistol reload: pouch {pouch:0.3}, hands {miss:0.3}"),
    );
    clips.push(reload);
    previews.push(preview(sk, "pistol_reload", &frames));
    Ok(clips)
}
