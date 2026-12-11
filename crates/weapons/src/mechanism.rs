//! The mechanism data of one weapon: a `.weapon` document.
//!
//! Units: metres for a slide, degrees for a turn, seconds for time. The frame
//! is the mesh document's (+z to the muzzle, +y up, +x the weapon's left).

use genos_json::Value;

/// The standard moving-part roles. Every weapon uses these names; a weapon
/// that has no such part leaves the role out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    BoltCarrier,
    ChargingHandle,
    Slide,
    Barrel,
    Trigger,
    Hammer,
    Magazine,
    MagRelease,
    BoltCatch,
    Selector,
    EjectionPortCover,
}

impl Role {
    pub const ALL: [Role; 11] = [
        Role::BoltCarrier,
        Role::ChargingHandle,
        Role::Slide,
        Role::Barrel,
        Role::Trigger,
        Role::Hammer,
        Role::Magazine,
        Role::MagRelease,
        Role::BoltCatch,
        Role::Selector,
        Role::EjectionPortCover,
    ];

    /// The role's name in data, and the name of its bone.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Role::BoltCarrier => "bolt_carrier",
            Role::ChargingHandle => "charging_handle",
            Role::Slide => "slide",
            Role::Barrel => "barrel",
            Role::Trigger => "trigger",
            Role::Hammer => "hammer",
            Role::Magazine => "magazine",
            Role::MagRelease => "mag_release",
            Role::BoltCatch => "bolt_catch",
            Role::Selector => "selector",
            Role::EjectionPortCover => "ejection_port_cover",
        }
    }

    /// The role a name stands for.
    ///
    /// # Errors
    /// The name is not a standard role; the error lists them.
    pub fn parse(name: &str) -> Result<Role, String> {
        Role::ALL.into_iter().find(|r| r.name() == name).ok_or_else(|| {
            let all: Vec<&str> = Role::ALL.iter().map(|r| r.name()).collect();
            format!("{name} is not a weapon role; the roles are {}", all.join(", "))
        })
    }
}

/// How a role's bone moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Along `axis` by the value in metres.
    Slide,
    /// About `axis` through `pivot` by the value in degrees.
    Turn,
}

/// A role that follows another one: its value is at least `map(leader)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    pub role: Role,
    /// Points (leader value, own value), leader values rising; linear
    /// between them and held past the ends.
    pub map: Vec<[f64; 2]>,
}

impl Follow {
    /// The own value for a leader value.
    #[must_use]
    pub fn eval(&self, leader: f64) -> f64 {
        let Some(first) = self.map.first() else { return 0.0 };
        if leader <= first[0] {
            return first[1];
        }
        for pair in self.map.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if leader <= b[0] {
                let span = b[0] - a[0];
                let t = if span > 0.0 { (leader - a[0]) / span } else { 1.0 };
                return a[1] + (b[1] - a[1]) * t;
            }
        }
        self.map.last().map_or(0.0, |last| last[1])
    }
}

/// One role's rig: its bone, the parts bound rigidly to it, and its motion.
#[derive(Clone, Debug, PartialEq)]
pub struct RoleRig {
    pub role: Role,
    pub bone: String,
    pub parts: Vec<String>,
    pub motion: Motion,
    /// Unit length.
    pub axis: [f64; 3],
    pub pivot: [f64; 3],
    /// The least and the most value.
    pub travel: [f64; 2],
    /// The value at rest.
    pub rest: f64,
    pub follows: Option<Follow>,
    /// Parts of the weapon this role's parts must never intersect.
    pub clear_of: Vec<String>,
}

/// A selector detent.
#[derive(Clone, Debug, PartialEq)]
pub struct Detent {
    pub name: String,
    /// The selector role's value (degrees).
    pub value: f64,
    /// The trigger is blocked here.
    pub safe: bool,
    /// The weapon fires while the trigger is held.
    pub auto: bool,
}

/// The cycle of one shot, as shares of `seconds`.
#[derive(Clone, Debug, PartialEq)]
pub struct Cycle {
    pub seconds: f64,
    /// Rounds a minute with the trigger held on an auto detent.
    pub rate_rpm: f64,
    /// The rearward stroke ends here.
    pub back: f64,
    /// The bolt rests at the rear until here.
    pub dwell: f64,
    /// The casing leaves the port here.
    pub eject_at: f64,
}

/// How long each hand action takes, seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Durations {
    pub rack: f64,
    pub mag_out: f64,
    pub mag_in: f64,
    pub release: f64,
}

/// The casing a shot throws out of the ejection port.
#[derive(Clone, Debug, PartialEq)]
pub struct Ejection {
    pub socket: String,
    /// Mean direction, unit length, weapon frame.
    pub direction: [f64; 3],
    /// Half angle of the cone round `direction`, degrees.
    pub spread_deg: f64,
    /// Metres a second, least and most.
    pub speed: [f64; 2],
    /// Radians a second about the casing's long axis, least and most.
    pub spin: [f64; 2],
    pub restitution: f64,
    /// Seconds a casing stays; it fades over the last quarter.
    pub lifetime: f64,
    /// Casing length and radius, metres (5.56 NATO: 0.045, 0.0048).
    pub length: f64,
    pub radius: f64,
}

/// The firer's face, for the casing clearance gate.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub eye: [f64; 3],
    pub cheek: [f64; 3],
    /// Least distance a casing keeps from both.
    pub clearance: f64,
}

/// A sight the firer can aim through. Its line runs through the socket
/// `socket` of the option worn in `slot` (a nested option's socket for an
/// offset mount), along the weapon's +z (parallel to the bore).
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    pub name: String,
    pub slot: String,
    pub socket: String,
    /// The eye's distance behind the socket on the line (metres), for a worn
    /// option that has no optic data. The fitted optic's own `eye_relief`
    /// is the one source when it has data ([`Mechanism::eye_relief`]).
    pub eye_relief: Option<f64>,
    /// The weapon's turn about its +z (the bore) that brings this sight
    /// upright, in degrees: -45 turns the top to the firer's left and brings
    /// a sight on the right 45 degree offset mount up to the eye.
    pub roll_deg: f64,
}

/// One weapon's mechanism data.
#[derive(Clone, Debug, PartialEq)]
pub struct Mechanism {
    pub key: Option<String>,
    pub name: String,
    /// The mesh document this drives: path, and its key.
    pub mesh_path: String,
    pub mesh_key: Option<String>,
    /// Simulation ticks a second.
    pub tick_hz: u32,
    pub capacity: u16,
    pub roles: Vec<RoleRig>,
    /// The role a shot cycles (`bolt_carrier` or `slide`).
    pub cycles: Role,
    /// The role a hand pulls to rack (`charging_handle` or `slide`).
    pub pulls: Role,
    /// The cycling role's value while it is held open on an empty magazine.
    pub lock_value: f64,
    /// The last shot holds the bolt open (a bolt catch or slide stop). An
    /// AK-pattern rifle has none (`"hold_open": false`): its bolt closes on
    /// an empty chamber, and an empty reload is a magazine, then a rack.
    pub hold_open: bool,
    /// The finish a new instance of this weapon takes (`finish`: wear and
    /// dirt, 0 to 1); `None` draws the maps as baked.
    pub finish: Option<crate::finish::Finish>,
    pub detents: Vec<Detent>,
    pub cycle: Cycle,
    pub durations: Durations,
    pub ejection: Ejection,
    /// Purpose to socket name: `muzzle`, `ejection_port`, `mag_well`, and the grabs.
    pub sockets: Vec<(String, String)>,
    pub actions: Vec<String>,
    pub face: Option<Face>,
    /// The sights, primary first.
    pub sights: Vec<Sight>,
    /// The optics the sights look through, each with the mesh documents
    /// that carry it (`crate::optic`).
    pub optics: Vec<crate::optic::Optic>,
    /// A point inside a solid part where a viewer parks unused casings and
    /// the flash marker (a skinned vertex cannot be hidden).
    pub park: [f64; 3],
    /// The human clip of each hand action and the socket of each grip.
    pub hands: crate::hands::Hands,
}

fn num(v: &Value, key: &str) -> Result<f64, String> {
    v.get(key).and_then(Value::as_f64).ok_or_else(|| format!("{key} is a number"))
}

fn num_or(v: &Value, key: &str, default: f64) -> Result<f64, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(x) => x.as_f64().ok_or_else(|| format!("{key} is a number")),
    }
}

/// The `sights` list of a mechanism document (none when absent).
fn sights(doc: &Value) -> Result<Vec<Sight>, String> {
    doc.get("sights")
        .and_then(Value::as_array)
        .map_or(&[][..], |l| l)
        .iter()
        .map(|s| {
            Ok(Sight {
                name: text(s, "name")?,
                slot: text(s, "slot")?,
                socket: text(s, "socket")?,
                eye_relief: s.get("eye_relief").and_then(Value::as_f64),
                roll_deg: num_or(s, "roll_deg", 0.0)?,
            })
        })
        .collect()
}

fn text(v: &Value, key: &str) -> Result<String, String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("{key} is text"))
}

fn vec3(v: &Value, key: &str) -> Result<[f64; 3], String> {
    let list = v.get(key).and_then(Value::as_array).ok_or_else(|| format!("{key} is [x, y, z]"))?;
    match list {
        [x, y, z] => Ok([
            x.as_f64().ok_or_else(|| format!("{key} is [x, y, z]"))?,
            y.as_f64().ok_or_else(|| format!("{key} is [x, y, z]"))?,
            z.as_f64().ok_or_else(|| format!("{key} is [x, y, z]"))?,
        ]),
        _ => Err(format!("{key} is [x, y, z]")),
    }
}

fn pair(v: &Value, key: &str) -> Result<[f64; 2], String> {
    let list = v.get(key).and_then(Value::as_array).ok_or_else(|| format!("{key} is [least, most]"))?;
    match list {
        [a, b] => Ok([
            a.as_f64().ok_or_else(|| format!("{key} is [least, most]"))?,
            b.as_f64().ok_or_else(|| format!("{key} is [least, most]"))?,
        ]),
        _ => Err(format!("{key} is [least, most]")),
    }
}

fn names(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn unit(a: [f64; 3], what: &str) -> Result<[f64; 3], String> {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len < 1e-9 {
        return Err(format!("{what} has no length"));
    }
    Ok([a[0] / len, a[1] / len, a[2] / len])
}

fn role_rig(v: &Value) -> Result<RoleRig, String> {
    let role = Role::parse(&text(v, "role")?)?;
    let at = role.name();
    let motion = match text(v, "motion")?.as_str() {
        "slide" => Motion::Slide,
        "turn" => Motion::Turn,
        other => return Err(format!("{at}: motion is slide or turn, not {other}")),
    };
    let travel = pair(v, "travel").map_err(|e| format!("{at}: {e}"))?;
    if travel[0] > travel[1] {
        return Err(format!("{at}: travel is [least, most]"));
    }
    let rest = num_or(v, "rest", travel[0])?;
    let follows = match v.get("follows") {
        None | Some(Value::Null) => None,
        Some(f) => {
            let map = f
                .get("map")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{at}: follows.map is a list of [leader, own]"))?
                .iter()
                .map(|p| match p.as_array() {
                    Some([a, b]) => Some([a.as_f64()?, b.as_f64()?]),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("{at}: follows.map is a list of [leader, own]"))?;
            if map.windows(2).any(|w| w[1][0] < w[0][0]) {
                return Err(format!("{at}: follows.map leader values rise"));
            }
            Some(Follow { role: Role::parse(&text(f, "role")?)?, map })
        }
    };
    Ok(RoleRig {
        role,
        bone: v.get("bone").and_then(Value::as_str).unwrap_or(at).to_owned(),
        parts: names(v, "parts"),
        motion,
        axis: unit(vec3(v, "axis").map_err(|e| format!("{at}: {e}"))?, &format!("{at} axis"))?,
        pivot: if v.get("pivot").is_some() { vec3(v, "pivot").map_err(|e| format!("{at}: {e}"))? } else { [0.0; 3] },
        travel,
        rest,
        follows,
        clear_of: names(v, "clear_of"),
    })
}

impl Mechanism {
    /// Read a `.weapon` document.
    ///
    /// # Errors
    /// The text is not JSON, not a `genos-weapon` document, or a field is
    /// missing or out of range; the error names it.
    pub fn parse(source: &str) -> Result<Mechanism, String> {
        let doc = genos_json::parse(source)?;
        Self::from_json(&doc)
    }

    /// Read a parsed `.weapon` document.
    ///
    /// # Errors
    /// As [`Mechanism::parse`].
    pub fn from_json(doc: &Value) -> Result<Mechanism, String> {
        if doc.get("format").and_then(Value::as_str) != Some("genos-weapon") {
            return Err("a weapon document has format genos-weapon".into());
        }
        let mesh = doc.get("mesh").ok_or("mesh is {path, key}")?;
        let mut roles = Vec::new();
        for r in doc.get("roles").and_then(Value::as_array).ok_or("roles is a list")? {
            let rig = role_rig(r)?;
            if roles.iter().any(|o: &RoleRig| o.role == rig.role) {
                return Err(format!("role {} is given twice", rig.role.name()));
            }
            roles.push(rig);
        }
        for rig in &roles {
            if let Some(f) = &rig.follows {
                if !roles.iter().any(|o| o.role == f.role) {
                    return Err(format!("{} follows {}, which has no rig", rig.role.name(), f.role.name()));
                }
            }
        }
        let cycles = Role::parse(&text(doc, "cycles")?)?;
        let pulls = Role::parse(&text(doc, "pulls")?)?;
        for need in [cycles, pulls, Role::Magazine] {
            if !roles.iter().any(|o| o.role == need) {
                return Err(format!("the weapon needs a {} rig", need.name()));
            }
        }
        let lock_value = num(doc, "lock_value")?;
        let cycled_rig = roles.iter().find(|o| o.role == cycles).ok_or("no cycled rig")?;
        if lock_value < cycled_rig.travel[0] || lock_value > cycled_rig.travel[1] {
            return Err(format!("lock_value {lock_value} is outside the travel of {}", cycles.name()));
        }
        let mut detents = Vec::new();
        for d in doc.get("detents").and_then(Value::as_array).ok_or("detents is a list")? {
            detents.push(Detent {
                name: text(d, "name")?,
                value: num(d, "value")?,
                safe: d.get("safe").and_then(Value::as_bool).unwrap_or(false),
                auto: d.get("auto").and_then(Value::as_bool).unwrap_or(false),
            });
        }
        if detents.is_empty() || detents.len() > 8 {
            return Err("detents has 1 to 8 entries".into());
        }
        let c = doc.get("cycle").ok_or("cycle is an object")?;
        let cycle = Cycle {
            seconds: num(c, "seconds")?,
            rate_rpm: num_or(c, "rate_rpm", 0.0)?,
            back: num_or(c, "back", 0.4)?,
            dwell: num_or(c, "dwell", 0.5)?,
            eject_at: num_or(c, "eject_at", 0.35)?,
        };
        if !(0.0 < cycle.back && cycle.back <= cycle.dwell && cycle.dwell < 1.0) || cycle.seconds <= 0.0 {
            return Err("cycle needs 0 < back <= dwell < 1 and seconds > 0".into());
        }
        let t = doc.get("durations").ok_or("durations is an object")?;
        let durations = Durations { rack: num(t, "rack")?, mag_out: num(t, "mag_out")?, mag_in: num(t, "mag_in")?, release: num(t, "release")? };
        let e = doc.get("ejection").ok_or("ejection is an object")?;
        let ejection = Ejection {
            socket: text(e, "socket")?,
            direction: unit(vec3(e, "direction")?, "ejection direction")?,
            spread_deg: num_or(e, "spread_deg", 0.0)?,
            speed: pair(e, "speed")?,
            spin: pair(e, "spin")?,
            restitution: num_or(e, "restitution", 0.3)?,
            lifetime: num_or(e, "lifetime", 2.0)?,
            length: num_or(e, "length", 0.045)?,
            radius: num_or(e, "radius", 0.0048)?,
        };
        let sockets = match doc.get("sockets") {
            Some(Value::Object(pairs)) => pairs.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned()))).collect(),
            _ => Vec::new(),
        };
        let face = match doc.get("face") {
            None | Some(Value::Null) => None,
            Some(f) => Some(Face { eye: vec3(f, "eye")?, cheek: vec3(f, "cheek")?, clearance: num(f, "clearance")? }),
        };
        let tick_hz = u32::try_from(doc.get("tick_hz").and_then(Value::as_u64).unwrap_or(240)).map_err(|_| "tick_hz is too large")?;
        (tick_hz > 0).then_some(()).ok_or("tick_hz is at least 1")?;
        Ok(Mechanism {
            key: doc.get("key").and_then(Value::as_str).map(str::to_owned),
            name: doc.get("name").and_then(Value::as_str).unwrap_or("weapon").to_owned(),
            mesh_path: text(mesh, "path").map_err(|e| format!("mesh: {e}"))?,
            mesh_key: mesh.get("key").and_then(Value::as_str).map(str::to_owned),
            tick_hz,
            capacity: u16::try_from(doc.get("capacity").and_then(Value::as_u64).ok_or("capacity is a whole number")?).map_err(|_| "capacity is too large")?,
            roles,
            cycles,
            pulls,
            lock_value,
            hold_open: doc.get("hold_open").and_then(Value::as_bool).unwrap_or(true), finish: crate::finish::Finish::from_json(doc.get("finish")).map_err(|e| format!("finish: {e}"))?,
            detents,
            cycle,
            durations,
            ejection,
            sockets,
            actions: names(doc, "actions"),
            face,
            sights: sights(doc).map_err(|e| format!("sights: {e}"))?, optics: crate::optic::optics(doc).map_err(|e| format!("optics: {e}"))?,
            park: if doc.get("park").is_some() { vec3(doc, "park")? } else { [0.0; 3] }, hands: crate::hands::Hands::from_json(doc.get("hands")).map_err(|e| format!("hands: {e}"))?,
        })
    }

    /// The rig of `role`, when the weapon has that part.
    #[must_use]
    pub fn rig(&self, role: Role) -> Option<&RoleRig> {
        self.roles.iter().find(|r| r.role == role)
    }

    /// The optic carried by the mesh document at `path` (an optic, or a
    /// mount or riser that holds one).
    #[must_use]
    pub fn optic_for(&self, path: &str) -> Option<&crate::optic::Optic> {
        self.optics.iter().find(|o| o.docs.iter().any(|d| d == path))
    }

    /// The eye relief of `sight` with the option at `worn` (a mesh document
    /// path) fitted: that optic's, else the sight's own.
    #[must_use]
    pub fn eye_relief(&self, sight: &Sight, worn: &str) -> Option<f64> {
        self.optic_for(worn).map(|o| o.eye_relief).or(sight.eye_relief)
    }

    /// The socket name that serves `purpose`.
    #[must_use]
    pub fn socket(&self, purpose: &str) -> Option<&str> {
        self.sockets.iter().find(|(p, _)| p == purpose).map(|(_, s)| s.as_str())
    }

    /// Seconds to ticks, rounded, at least one.
    #[must_use]
    pub fn ticks(&self, seconds: f64) -> u32 {
        let t = (seconds * f64::from(self.tick_hz)).round().max(1.0);
        // Whole ticks: the value is positive and far under u32::MAX for any real action.
        format!("{t:.0}").parse().unwrap_or(1)
    }

    /// The tick at `seconds`, rounded; 0 at or before 0.
    #[must_use]
    pub fn tick_at(&self, seconds: f64) -> u32 {
        let t = (seconds * f64::from(self.tick_hz)).round().max(0.0);
        format!("{t:.0}").parse().unwrap_or(0)
    }

    /// The index of the detent named `name`.
    #[must_use]
    pub fn detent(&self, name: &str) -> Option<u8> {
        self.detents.iter().position(|d| d.name == name).and_then(|i| u8::try_from(i).ok())
    }
}
