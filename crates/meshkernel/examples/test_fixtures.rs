//! Build the engine's test fixture meshes with kernel commands: the test
//! mannequin, the test rifle with one attachment per slot, and the test
//! pistol. They are test fixtures, not game art. Run it from the repository
//! root after a change to the shared test skeleton or to this file, then
//! commit the files it writes.
//!
//! `cargo run -p genos-meshkernel --example test_fixtures -- --help`

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use genos_json::Value;
use genos_meshkernel::document::Documents;
use genos_meshkernel::Mesh;

const HELP: &str = "\
test_fixtures: build the engine's test fixture meshes with kernel commands.

USAGE:
  test_fixtures [--out <dir>] [--skeleton <path>] [--weapon-socket x,y,z,rx,ry,rz]

OPTIONS:
  --out <dir>         Folder for the meshes (default: assets/test/meshes).
                      It writes test_mannequin.json, test_rifle.json,
                      test_pistol.json and test_rifle/test_<slot>.json.
  --skeleton <path>   The test skeleton the mannequin copies its bones from
                      and links to (default:
                      assets/test/rigs/test_humanoid.skeleton).
  --weapon-socket x,y,z,rx,ry,rz
                      The mannequin's weapon socket on the weapon bone:
                      position (m) and Euler degrees (default: the test
                      skeleton's, -0.62259,0.92494,0.04306,22,16,0). Give it
                      with a --skeleton whose right hand is elsewhere, such
                      as assets/rigs/humanoid.skeleton (its socket is in
                      tools/character/soldier_s3a/fit_skeleton.py's output).
  -h, --help          Show this help text and exit.

Run it from the repository root: the documents link to the test skeleton,
clip sets and animator by paths from there. A file that is already there
keeps its key.
";

/// The project paths the documents link to.
const MATERIALS: &str = "assets/test/materials";
const ANIM: &str ="assets/test/anims/test_humanoid.anim";
const CLIP_SETS: [&str; 5] = ["hands", "locomotion", "combat", "aim", "directional"];
/// The skin shoulder pocket from the right clavicle's head (the soldier's
/// skin socket on the dressed soldier, `tools/character/soldier_a3/body.py` `WEAR_POCKET` (A7)), and how far a
/// worn coat's and plate carrier's faces put it, (inboard, up, forward) (`WEAR_POCKET`).
const POCKET_FROM_CLAVICLE: [f64; 3] = [-0.0855, -0.0127, 0.0163];
const COAT_OUT: [f64; 3] = [0.0003, 0.0015, 0.0024];
const CARRIER_OUT: [f64; 3] = [0.0056, 0.002, 0.0138];
const RIFLE_CLIPS: &str = "assets/test/anims/test_humanoid_rifle.clips";
const PISTOL_CLIPS: &str = "assets/test/anims/test_humanoid_pistol.clips";

/// The character's `weapon` socket: on the `weapon` bone, at the centre of
/// the closed right hand, turned to the weapon's axes in the hand.
const WEAPON_SOCKET: ([f64; 3], [f64; 3]) = ([-0.62259, 0.92494, 0.04306], [22.0, 16.0, 0.0]);

struct Args {
    out: PathBuf,
    skeleton: String,
    weapon_socket: ([f64; 3], [f64; 3]),
}

fn socket(text: &str) -> Result<([f64; 3], [f64; 3]), String> {
    let n: Vec<f64> = text.split(',').map(|s| s.trim().parse::<f64>().map_err(|_| format!("--weapon-socket: {s} is not a number"))).collect::<Result<_, _>>()?;
    match n[..] {
        [x, y, z, rx, ry, rz] => Ok(([x, y, z], [rx, ry, rz])),
        _ => Err("--weapon-socket is six numbers: x,y,z,rx,ry,rz".into()),
    }
}

fn parse(raw: &[String]) -> Result<Option<Args>, String> {
    let mut args = Args { out: PathBuf::from("assets/test/meshes"), skeleton: "assets/test/rigs/test_humanoid.skeleton".to_owned(), weapon_socket: WEAPON_SOCKET };
    let mut it = raw.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--skeleton" => args.skeleton = value("--skeleton")?,
            "--weapon-socket" => args.weapon_socket = socket(&value("--weapon-socket")?)?,
            other => return Err(format!("unknown argument {other}; run with --help")),
        }
    }
    Ok(Some(args))
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&raw) {
        Ok(Some(args)) => args,
        Ok(None) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("test_fixtures: {e}");
            return ExitCode::FAILURE;
        }
    };
    match build(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("test_fixtures: {e}");
            ExitCode::FAILURE
        }
    }
}

fn build(args: &Args) -> Result<(), String> {
    let attachments = rifle_attachments(&args.out)?;
    let rifle = rifle(&args.out, &attachments)?;
    let pistol = pistol(&args.out)?;
    mannequin(args, &rifle, &pistol)
}

/// One document open in its own store, edited with JSON commands.
struct Doc {
    docs: Documents,
    name: String,
}

impl Doc {
    fn new(name: &str) -> Result<Self, String> {
        let mut docs = Documents::new();
        docs.open(name, Mesh::new())?;
        Ok(Self { docs, name: name.to_owned() })
    }

    fn run(&mut self, command: &str) -> Result<Value, String> {
        let request = genos_json::parse(command).map_err(|e| format!("{command}: {e}"))?;
        self.docs.execute(&self.name, "test_fixtures", &request, None).map_err(|e| format!("{}: {command}: {e}", self.name))
    }

    /// A primitive at `at`, turned by `rotate` (Euler degrees), as part
    /// `part` with recipe `material`. It stays selected.
    fn add(&mut self, primitive: &str, at: [f64; 3], rotate: [f64; 3], part: &str, material: Option<&str>) -> Result<(), String> {
        self.run(&format!(r#"{{"command":"add_primitive","primitive":{primitive},"at":{},"rotate":{}}}"#, v(at), v(rotate)))?;
        self.run(&format!(r#"{{"command":"add_part","name":"{part}"}}"#))?;
        if let Some(material) = material {
            let path = format!("{MATERIALS}/{material}.recipe");
            let key = registry_key(&path).map_or_else(String::new, |k| format!(r#","key":"{k}""#));
            self.run(&format!(r#"{{"command":"set_part_material","name":"{part}","material":{{"path":"{path}"{key}}}}}"#))?;
        }
        Ok(())
    }

    /// Save to `path` and return the document's key.
    fn save(&mut self, path: &Path) -> Result<String, String> {
        self.run(r#"{"command":"select","by":"none"}"#)?;
        self.run(&format!(r#"{{"command":"save","path":"{}"}}"#, path.display()))?;
        // A fixture is the result, not the session that built it.
        let history = PathBuf::from(format!("{}.history.json", path.display()));
        if history.exists() {
            std::fs::remove_file(&history).map_err(|e| format!("{}: {e}", history.display()))?;
        }
        let faces = self.docs.value(&self.name)?.model.faces.len();
        println!("{} ({faces} faces)", path.display());
        key_of(path)
    }
}

fn v(p: [f64; 3]) -> String {
    format!("[{},{},{}]", p[0], p[1], p[2])
}

fn key_of(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value = genos_json::parse(&text)?;
    value.get("key").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("{} has no key", path.display()))
}

/// The key `asset-registry.jsonl` holds for `path`, for a file that has no
/// key field of its own (a recipe). `None` before `genos-assets sync` lists it.
fn registry_key(path: &str) -> Option<String> {
    let text = std::fs::read_to_string("asset-registry.jsonl").ok()?;
    text.lines().filter_map(|line| genos_json::parse(line).ok()).find(|line| line.get("path").and_then(Value::as_str) == Some(path)).and_then(|line| line.get("key").and_then(Value::as_str).map(str::to_owned))
}

/// A reference to a project file, with its key.
fn reference(path: &str) -> Result<String, String> {
    Ok(format!(r#"{{"path":"{path}","key":"{}"}}"#, key_of(Path::new(path))?))
}

fn cylinder(radius: f64, height: f64, segments: u32) -> String {
    format!(r#"{{"kind":"cylinder","radius":{radius},"height":{height},"segments":{segments}}}"#)
}

fn cuboid(size: [f64; 3]) -> String {
    format!(r#"{{"kind":"cuboid","size":{}}}"#, v(size))
}

fn sphere(radius: f64, segments: u32, rings: u32) -> String {
    format!(r#"{{"kind":"uv_sphere","radius":{radius},"segments":{segments},"rings":{rings}}}"#)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(d: [f64; 3]) -> f64 {
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The `rotate` (X, then Y, then Z, degrees) that turns +Y onto `d`, and
/// keeps +Z near +Z for a limb that is not near Z.
fn turn_to(d: [f64; 3]) -> [f64; 3] {
    let n = length(d).max(1e-12);
    let d = [d[0] / n, d[1] / n, d[2] / n];
    [d[2].clamp(-1.0, 1.0).asin().to_degrees(), 0.0, (-d[0]).atan2(d[1]).to_degrees()]
}

/// One primitive of an attachment: the primitive, where, its turn, its part
/// and its recipe.
type Piece = (String, [f64; 3], [f64; 3], &'static str, &'static str);

/// The rifle's attachments, one option per slot, each with its origin at the
/// rifle's socket of the slot's name. Returns (slot, path, key).
fn rifle_attachments(out: &Path) -> Result<Vec<(String, String, String)>, String> {
    let dir = out.join("test_rifle");
    let mut made = Vec::new();
    let z = [90.0, 0.0, 0.0];
    let none = [0.0; 3];
    let pieces: [(&str, Vec<Piece>); 5] = [
        ("optic", vec![(cylinder(0.018, 0.12, 24), [0.0, 0.032, 0.0], z, "test_optic_tube", "test_coated"), (cuboid([0.02, 0.014, 0.05]), [0.0, 0.007, 0.0], none, "test_optic_mount", "test_metal")]),
        ("muzzle", vec![(cylinder(0.011, 0.05, 24), [0.0, 0.0, 0.025], z, "test_muzzle_body", "test_coated")]),
        ("foregrip", vec![(cylinder(0.014, 0.09, 24), [0.0, -0.045, 0.0], none, "test_foregrip_body", "test_dielectric")]),
        ("rail_side", vec![(cylinder(0.012, 0.09, 24), [0.02, 0.0, 0.0], z, "test_light_body", "test_coated"), (cuboid([0.012, 0.016, 0.03]), [0.006, 0.0, 0.0], none, "test_light_mount", "test_metal")]),
        ("magazine", vec![(cuboid([0.022, 0.16, 0.07]), [0.0, -0.08, 0.01], [-10.0, 0.0, 0.0], "test_magazine_body", "test_dielectric")]),
    ];
    for (slot, parts) in pieces {
        let mut doc = Doc::new(&format!("test_{slot}"))?;
        for (primitive, at, rotate, part, material) in parts {
            doc.add(&primitive, at, rotate, part, Some(material))?;
        }
        if slot == "foregrip" {
            // The off hand's IK target when it is fitted: 1 cm behind the rifle's own foregrip_l, so a test sees which one wins.
            // The M4 vertical grip's socket (0.071, -0.0572, -0.028) is 6 mm past the test mannequin's reach.
            doc.run(r#"{"command":"set_socket","name":"foregrip_l","position":[0.0423,-0.061,-0.083]}"#)?;
        }
        let file = dir.join(format!("test_{slot}.json"));
        let key = doc.save(&file)?;
        made.push((slot.to_owned(), file.display().to_string(), key));
    }
    Ok(made)
}

/// The test rifle: bore along +Z, +Y up, +X its left, in the M4's frame and
/// with its sockets, so the shared hand poses and the aim fit it.
fn rifle(out: &Path, attachments: &[(String, String, String)]) -> Result<(String, String), String> {
    let mut doc = Doc::new("test_rifle")?;
    let z = [90.0, 0.0, 0.0];
    let none = [0.0; 3];
    doc.add(&cuboid([0.03, 0.06, 0.26]), [0.0, 0.035, 0.07], none, "test_receiver", Some("test_coated"))?;
    doc.add(&cylinder(0.022, 0.16, 64), [0.0, 0.044, 0.28], z, "test_handguard", Some("test_dielectric"))?;
    doc.add(&cylinder(0.008, 0.12, 48), [0.0, 0.044, 0.42], z, "test_barrel", Some("test_coated"))?;
    doc.add(&cylinder(0.015, 0.24, 48), [0.0, 0.04, -0.18], z, "test_buffer_tube", Some("test_metal"))?;
    doc.add(&cuboid([0.04, 0.09, 0.14]), [0.0, 0.02, -0.25], none, "test_stock", Some("test_dielectric"))?;
    doc.add(&cuboid([0.03, 0.09, 0.035]), [0.0, -0.045, -0.035], [-20.0, 0.0, 0.0], "test_grip", Some("test_dielectric"))?;
    doc.add(&cuboid([0.034, 0.03, 0.07]), [0.0, 0.0, 0.09], none, "test_magwell", Some("test_coated"))?;
    doc.add(&cuboid([0.004, 0.012, 0.05]), [0.0, -0.012, 0.025], none, "test_trigger_guard", Some("test_metal"))?;
    for k in 0..30_u8 {
        let at = [0.0, 0.068, -0.04 + f64::from(k) * 0.0075];
        doc.add(&cuboid([0.022, 0.006, 0.004]), at, none, &format!("test_rail_{k:02}"), Some("test_metal"))?;
    }
    doc.run(r#"{"command":"add_bone","name":"weapon","position":[0,-0.03,-0.03],"tail":[0,-0.03,0.1]}"#)?;
    let sockets: [(&str, [f64; 3]); 7] = [
        ("optic", [0.0, 0.0758, 0.05]),
        ("muzzle", [0.0, 0.044, 0.4795]),
        ("foregrip", [0.0, 0.0122, 0.255]),
        ("rail_side", [0.0318, 0.044, 0.27]),
        ("magazine", [0.0, 0.0129, 0.09]),
        ("grip_r", [0.0, -0.059, -0.042]),
        ("foregrip_l", [0.0423, -0.0488, 0.182]),
    ];
    for (name, at) in sockets {
        doc.run(&format!(r#"{{"command":"set_socket","name":"{name}","bone":"weapon","position":{}}}"#, v(at)))?;
    }
    for (order, (slot, path, key)) in (1_u8..).zip(attachments) {
        let optional = slot == "foregrip" || slot == "rail_side";
        doc.run(&format!(
            r#"{{"command":"set_slot","name":"{slot}","order":{order},"optional":{optional},"default":"test_{slot}","options":[{{"name":"test_{slot}","mesh":{{"path":"{path}","key":"{key}"}}}}]}}"#
        ))?;
    }
    let file = out.join("test_rifle.json");
    let key = doc.save(&file)?;
    Ok((file.display().to_string(), key))
}

/// The test pistol: a slide, a frame and a raked grip, with the support hand
/// left of and below the shooting wrist.
fn pistol(out: &Path) -> Result<(String, String), String> {
    let mut doc = Doc::new("test_pistol")?;
    let none = [0.0; 3];
    doc.add(&cuboid([0.025, 0.03, 0.186]), [0.0, 0.012, 0.03], none, "test_slide", Some("test_coated"))?;
    doc.add(&cuboid([0.022, 0.02, 0.15]), [0.0, -0.012, 0.035], none, "test_frame", Some("test_dielectric"))?;
    doc.add(&cuboid([0.028, 0.1, 0.045]), [0.0, -0.06, -0.04], [-22.0, 0.0, 0.0], "test_grip", Some("test_dielectric"))?;
    doc.add(&cylinder(0.005, 0.02, 16), [0.0, 0.012, 0.13], [90.0, 0.0, 0.0], "test_barrel", Some("test_metal"))?;
    let sockets: [(&str, [f64; 3]); 4] = [("grip_r", [0.0, -0.05, -0.035]), ("foregrip_l", [0.055, -0.095, -0.045]), ("muzzle", [0.0, 0.0, 0.12]), ("sight", [0.0, 0.026, -0.062])];
    for (name, at) in sockets {
        doc.run(&format!(r#"{{"command":"set_socket","name":"{name}","position":{}}}"#, v(at)))?;
    }
    // The pistol sits in the hand at its own angle (the production pistol's, from upper.py --fit-pistol-grip).
    doc.run(r#"{"command":"set_socket","name":"grip_r","position":[0,-0.05,-0.035],"rotation":[-31.51,53.91,-17.56]}"#)?;
    let file = out.join("test_pistol.json");
    let key = doc.save(&file)?;
    Ok((file.display().to_string(), key))
}

/// One bone of the test skeleton.
struct Bone {
    name: String,
    parent: Option<String>,
    head: [f64; 3],
    tail: [f64; 3],
}

fn point(value: Option<&Value>) -> Option<[f64; 3]> {
    match value.and_then(Value::as_array) {
        Some([x, y, z]) => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

/// The skeleton's bones, each after its parent.
fn bones(path: &str) -> Result<Vec<Bone>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let value = genos_json::parse(&text)?;
    let list = value.get("bones").and_then(Value::as_array).ok_or_else(|| format!("{path} has no bones"))?;
    let mut all = Vec::new();
    for b in list {
        let name = b.get("name").and_then(Value::as_str).ok_or("a bone needs name")?.to_owned();
        let head = point(b.get("position")).ok_or_else(|| format!("{name} needs position"))?;
        let tail = point(b.get("tail")).ok_or_else(|| format!("{name} needs tail"))?;
        all.push(Bone { name, parent: b.get("parent").and_then(Value::as_str).map(str::to_owned), head, tail });
    }
    let mut ordered: Vec<Bone> = Vec::new();
    while !all.is_empty() {
        let ready = all.iter().position(|b| b.parent.as_ref().is_none_or(|p| ordered.iter().any(|o| &o.name == p))).ok_or("the skeleton's parents form a loop or name a missing bone")?;
        ordered.push(all.remove(ready));
    }
    Ok(ordered)
}

/// A primitive weighted whole to bone `on`.
fn piece(doc: &mut Doc, primitive: &str, at: [f64; 3], rotate: [f64; 3], on: &str) -> Result<(), String> {
    doc.run(&format!(r#"{{"command":"add_primitive","primitive":{primitive},"at":{},"rotate":{}}}"#, v(at), v(rotate)))?;
    doc.run(&format!(r#"{{"command":"set_weights","weights":[{{"bone":"{on}","weight":1}}]}}"#))?;
    Ok(())
}

/// A limb segment on bone `on`: a cylinder from `from` to `to`, half a radius
/// past each end so neighbouring segments overlap.
fn limb(doc: &mut Doc, from: [f64; 3], to: [f64; 3], radius: f64, segments: u32, on: &str) -> Result<(), String> {
    let d = sub(to, from);
    let mid = [f64::midpoint(from[0], to[0]), f64::midpoint(from[1], to[1]), f64::midpoint(from[2], to[2])];
    piece(doc, &cylinder(radius, length(d) + radius, segments), mid, turn_to(d), on)
}

/// The test mannequin: one rigid capsule, box or sphere per bone on the test
/// skeleton's rest pose, each weighted whole to its bone.
fn mannequin(args: &Args, rifle: &(String, String), pistol: &(String, String)) -> Result<(), String> {
    let bones = bones(&args.skeleton)?;
    let mut doc = Doc::new("test_mannequin")?;
    for b in &bones {
        let parent = b.parent.as_ref().map_or_else(|| "null".to_owned(), |p| format!(r#""{p}""#));
        doc.run(&format!(r#"{{"command":"add_bone","name":"{}","parent":{parent},"position":{},"tail":{},"dqs_blend":1}}"#, b.name, v(b.head), v(b.tail)))?;
    }
    let bone = |name: &str| bones.iter().find(|b| b.name == name).ok_or_else(|| format!("the skeleton has no {name}"));
    // Torso, neck and head.
    let none = [0.0; 3];
    piece(&mut doc, &cuboid([0.3, 0.2, 0.19]), [0.0, 0.95, 0.0], none, "pelvis")?;
    // A skeleton with the neck and the spine split in two (the soldier's) gets a piece on each.
    if bone("spine_1").is_ok() {
        piece(&mut doc, &cuboid([0.27, 0.1, 0.17]), [0.0, 1.12, 0.0], none, "spine_1")?;
        piece(&mut doc, &cuboid([0.27, 0.12, 0.17]), [0.0, 1.22, 0.0], none, "spine_2")?;
    } else {
        piece(&mut doc, &cuboid([0.27, 0.2, 0.17]), [0.0, 1.145, 0.0], none, "spine")?;
    }
    piece(&mut doc, &cuboid([0.36, 0.25, 0.21]), [0.0, 1.365, 0.0], none, "chest")?;
    let head = bone("head")?;
    for name in ["neck", "neck_1", "neck_2"] {
        if let Ok(neck) = bone(name) {
            limb(&mut doc, neck.head, neck.tail, 0.05, 16, name)?;
        }
    }
    piece(&mut doc, &sphere(0.105, 20, 12), [0.0, 1.67, 0.02], none, "head")?;
    // The nose shows which way the mannequin faces (+Z).
    piece(&mut doc, &cuboid([0.03, 0.04, 0.04]), [0.0, 1.665, head.head[2] + 0.115], none, "head")?;
    for side in ["l", "r"] {
        let b = |stem: &str| bone(&format!("{stem}_{side}"));
        let clavicle = b("clavicle")?;
        limb(&mut doc, clavicle.head, clavicle.tail, 0.04, 12, &clavicle.name)?;
        // Upper arm and forearm, each split at its twist bone.
        for (stem, twist, radius) in [("upper_arm", "upper_arm_twist", 0.045), ("forearm", "forearm_twist", 0.038)] {
            let (main, half) = (b(stem)?, b(twist)?);
            piece(&mut doc, &sphere(radius * 1.1, 16, 8), main.head, none, &main.name)?;
            limb(&mut doc, main.head, half.head, radius, 16, &main.name)?;
            limb(&mut doc, half.head, main.tail, radius * 0.9, 16, &half.name)?;
        }
        // The palm: a box from the wrist to the knuckles, wide across the fingers.
        let hand = b("hand")?;
        let knuckles = b("middle_1")?.head;
        let reach = sub(knuckles, hand.head);
        let centre = [hand.head[0] + reach[0] * 0.5, hand.head[1] + reach[1] * 0.5, 0.05];
        piece(&mut doc, &sphere(0.03, 12, 6), hand.head, none, &hand.name)?;
        piece(&mut doc, &cuboid([0.028, length(reach) + 0.02, 0.085]), centre, turn_to(reach), &hand.name)?;
        for finger in ["thumb", "index", "middle", "ring", "pinky"] {
            let radius = if finger == "thumb" { 0.011 } else { 0.0085 };
            for k in 1..=3 {
                let segment = b(&format!("{finger}_{k}"))?;
                limb(&mut doc, segment.head, segment.tail, radius, 8, &segment.name)?;
            }
        }
        // Legs.
        for (stem, radius) in [("thigh", 0.07), ("shin", 0.05)] {
            let segment = b(stem)?;
            piece(&mut doc, &sphere(radius * 1.05, 16, 8), segment.head, none, &segment.name)?;
            limb(&mut doc, segment.head, segment.tail, radius, 20, &segment.name)?;
        }
        // The foot from the heel to the ball, flat on the floor; the toes beyond.
        let (foot, toes) = (b("foot")?, b("toes")?);
        piece(&mut doc, &sphere(0.04, 12, 6), foot.head, none, &foot.name)?;
        let heel = foot.head[2] - 0.06;
        let ball = toes.head[2];
        piece(&mut doc, &cuboid([0.09, 0.08, ball - heel]), [foot.head[0], 0.04, f64::midpoint(heel, ball)], none, &foot.name)?;
        piece(&mut doc, &cuboid([0.085, 0.035, 0.06]), [toes.head[0], 0.0175, ball + 0.03], none, &toes.name)?;
    }
    doc.run(r#"{"command":"select","by":"all"}"#)?;
    doc.run(r#"{"command":"add_part","name":"body"}"#)?;
    doc.run(r#"{"command":"set_part_color","name":"body","color":[0.55,0.56,0.6]}"#)?;
    doc.run(r#"{"command":"set_slot","name":"body","order":0,"optional":false,"default":"body","options":[{"name":"body","parts":["body"]}]}"#)?;
    // The rifle's butt goes on `shoulder_pocket_r`: the skin pocket on the
    // right clavicle, which a worn coat and plate carrier each move out to
    // their face (the outermost worn one wins). They show no parts here and
    // are off by default; each brings its own aim set when worn.
    let clavicle = bone("clavicle_r")?.head;
    let pocket = |out: [f64; 3]| [clavicle[0] + POCKET_FROM_CLAVICLE[0] + out[0], clavicle[1] + POCKET_FROM_CLAVICLE[1] + out[1], clavicle[2] + POCKET_FROM_CLAVICLE[2] + out[2]];
    doc.run(&format!(r#"{{"command":"set_socket","name":"shoulder_pocket_r","bone":"clavicle_r","position":{}}}"#, v(pocket([0.0; 3]))))?;
    for (slot, order, out) in [("coat", 1, COAT_OUT), ("carrier", 3, CARRIER_OUT)] {
        doc.run(&format!(
            r#"{{"command":"set_slot","name":"{slot}","order":{order},"optional":true,"options":[{{"name":"test_{slot}","parts":[],"clip_sets":[{}],"sockets":[{{"name":"shoulder_pocket_r","bone":"clavicle_r","position":{}}}]}}]}}"#,
            reference(&format!("assets/test/anims/test_humanoid_{slot}.clips"))?,
            v(pocket(out))
        ))?;
    }
    let (wpos, wrot) = args.weapon_socket;
    doc.run(&format!(r#"{{"command":"set_socket","name":"weapon","bone":"weapon","position":{},"rotation":{}}}"#, v(wpos), v(wrot)))?;
    doc.run(&format!(
        r#"{{"command":"set_slot","name":"weapon","order":9,"optional":false,"default":"test_rifle","options":[{{"name":"test_rifle","mesh":{{"path":"{}","key":"{}"}},"clip_sets":[{}]}},{{"name":"test_pistol","mesh":{{"path":"{}","key":"{}"}},"clip_sets":[{}]}}]}}"#,
        rifle.0,
        rifle.1,
        reference(RIFLE_CLIPS)?,
        pistol.0,
        pistol.1,
        reference(PISTOL_CLIPS)?
    ))?;
    doc.run(&format!(r#"{{"command":"set_skeleton","skeleton":{}}}"#, reference(&args.skeleton)?))?;
    doc.run(&format!(r#"{{"command":"set_anim","anim":{}}}"#, reference(ANIM)?))?;
    let sets: Vec<String> = CLIP_SETS.iter().map(|s| reference(&format!("assets/test/anims/test_humanoid_{s}.clips"))).collect::<Result<_, _>>()?;
    doc.run(&format!(r#"{{"command":"set_clip_sets","clip_sets":[{}]}}"#, sets.join(",")))?;
    doc.save(&args.out.join("test_mannequin.json"))?;
    Ok(())
}
