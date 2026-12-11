//! Optic data and the optics of aiming through it (`docs/systems/scopes.md`).
//!
//! Each entry of the `.weapon` `optics` list is one optic: what it does to the
//! image (magnified or reflex), its eye relief and exit pupil, its lens and
//! its reticle, and the mesh documents that carry it. The math here is
//! headless (f64, no renderer): a server can compute the eye, the zero point
//! and the reflex parallax from the data alone.
//!
//! Frame: the weapon mesh's (+z to the muzzle, +y up, +x the weapon's left).

use genos_json::Value;

/// Radians in one minute of angle.
pub const MOA: f64 = std::f64::consts::PI / 10_800.0;

/// What the optic does to the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpticKind {
    /// A telescope (the ACOG): magnified, with an exit pupil and a field stop.
    Magnified,
    /// A reflex sight: 1x, a dot at its parallax-free distance.
    Reflex,
    /// A holographic sight: drawn as a reflex sight with a ring and a dot.
    Holographic,
    /// Iron sights: no lens.
    Iron,
}

impl OpticKind {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "magnified" => Ok(Self::Magnified),
            "reflex" => Ok(Self::Reflex),
            "holographic" => Ok(Self::Holographic),
            "iron" => Ok(Self::Iron),
            _ => Err(format!("kind is magnified, reflex, holographic or iron, got {name}")),
        }
    }
}

/// Where a magnified optic's reticle sits (ADR 0052). A first-focal-plane
/// reticle grows with the magnification; a second-focal-plane reticle keeps
/// its apparent size. For a fixed-power optic (the ACOG) both draw the same;
/// the data records which one the real sight is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocalPlane {
    First,
    Second,
}

impl FocalPlane {
    fn parse(name: Option<&str>) -> Result<Self, String> {
        match name {
            None | Some("first") => Ok(Self::First),
            Some("second") => Ok(Self::Second),
            Some(other) => Err(format!("focal_plane is first or second, got {other}")),
        }
    }
}

/// The reticle: a shape in the image's angles.
#[derive(Clone, Debug, PartialEq)]
pub struct Reticle {
    /// `chevron`, `dot` or `ring_dot`.
    pub shape: String,
    /// The chevron's width, the dot's diameter, or the ring's diameter.
    pub size_moa: f64,
    pub color: [f64; 3],
    /// The optic's own illumination, 0 to 1 (a game or the settings scale it).
    pub illumination: f64,
    /// Etched in the glass: black where it is not lit.
    pub etched: bool,
}

/// One optic.
#[derive(Clone, Debug, PartialEq)]
pub struct Optic {
    pub name: String,
    /// The mesh documents that carry this optic: the optic, and any mount or
    /// riser that holds it.
    pub docs: Vec<String>,
    pub kind: OpticKind,
    pub magnification: f64,
    /// The eye's distance behind the `sight_line` socket for the full image.
    pub eye_relief: f64,
    pub exit_pupil_mm: f64,
    /// The true field of view, the whole cone, in degrees.
    pub field_of_view_deg: f64,
    /// Half width and half height of the lens or window at the `sight_line` socket.
    pub lens_half: [f64; 2],
    /// The weapon's surfaces cut between these depths along the axis from the
    /// socket (the optic's inside and glass); a large far value reaches the world.
    pub cut: [f64; 2],
    pub reticle: Reticle,
    /// The distance at which the reticle crosses the bore's line.
    pub zero_m: f64,
    /// The distance with no parallax between the reticle and the target: a
    /// reflex sight's dot, a magnified optic's focus (default 50 m).
    pub parallax_free_m: f64,
    /// A magnified optic's reticle plane (default first).
    pub focal_plane: FocalPlane,
    pub tint: [f64; 3],
    pub distortion: f64,
}

fn num(v: &Value, key: &str, default: Option<f64>) -> Result<f64, String> {
    match (v.get(key), default) {
        (None | Some(Value::Null), Some(d)) => Ok(d),
        (Some(x), _) => x.as_f64().ok_or_else(|| format!("{key} is a number")),
        (None, None) => Err(format!("{key} is a number")),
    }
}

fn triple(v: &Value, key: &str, default: [f64; 3]) -> Result<[f64; 3], String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Array(a)) if a.len() == 3 => {
            let mut out = [0.0; 3];
            for (o, x) in out.iter_mut().zip(a) {
                *o = x.as_f64().ok_or_else(|| format!("{key} is three numbers"))?;
            }
            Ok(out)
        }
        Some(_) => Err(format!("{key} is three numbers")),
    }
}

fn pair(v: &Value, key: &str) -> Result<[f64; 2], String> {
    match v.get(key) {
        Some(Value::Array(a)) if a.len() == 2 => Ok([
            a[0].as_f64().ok_or_else(|| format!("{key} is two numbers"))?,
            a[1].as_f64().ok_or_else(|| format!("{key} is two numbers"))?,
        ]),
        _ => Err(format!("{key} is two numbers")),
    }
}

impl Optic {
    /// One entry of the `optics` list.
    ///
    /// # Errors
    /// A missing or wrong field, by name.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let name = v.get("name").and_then(Value::as_str).ok_or("name is text")?.to_owned();
        let at = |e: String| format!("{name}: {e}");
        let kind = OpticKind::parse(v.get("kind").and_then(Value::as_str).ok_or_else(|| at("kind is text".into()))?).map_err(at)?;
        let docs = v.get("docs").and_then(Value::as_array).map_or(&[][..], |a| a).iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        if docs.is_empty() {
            return Err(at("docs lists at least one mesh document".into()));
        }
        let r = v.get("reticle").ok_or_else(|| at("reticle is an object".into()))?;
        let reticle = Reticle {
            shape: r.get("shape").and_then(Value::as_str).unwrap_or("dot").to_owned(),
            size_moa: num(r, "size_moa", Some(2.0)).map_err(at)?,
            color: triple(r, "color", [1.0, 0.1, 0.05]).map_err(at)?,
            illumination: num(r, "illumination", Some(1.0)).map_err(at)?,
            etched: r.get("etched").and_then(Value::as_bool).unwrap_or(false),
        };
        if !["chevron", "dot", "ring_dot"].contains(&reticle.shape.as_str()) {
            return Err(at(format!("reticle shape is chevron, dot or ring_dot, got {}", reticle.shape)));
        }
        let magnification = num(v, "magnification", Some(1.0)).map_err(at)?;
        if !(1.0..=40.0).contains(&magnification) {
            return Err(at(format!("magnification is 1 to 40, got {magnification}")));
        }
        Ok(Self {
            kind,
            docs,
            magnification,
            eye_relief: num(v, "eye_relief", None).map_err(at)?,
            exit_pupil_mm: num(v, "exit_pupil_mm", Some(0.0)).map_err(at)?,
            field_of_view_deg: num(v, "field_of_view_deg", Some(0.0)).map_err(at)?,
            lens_half: pair(v, "lens_half").map_err(at)?,
            cut: pair(v, "cut").map_err(at)?,
            reticle,
            zero_m: num(v, "zero_m", Some(100.0)).map_err(at)?,
            parallax_free_m: num(v, "parallax_free_m", Some(50.0)).map_err(at)?,
            focal_plane: FocalPlane::parse(v.get("focal_plane").and_then(Value::as_str)).map_err(at)?,
            tint: triple(v, "tint", [1.0; 3]).map_err(at)?,
            distortion: num(v, "distortion", Some(0.0)).map_err(at)?,
            name,
        })
    }

    /// The point the reticle aims at, in the weapon's frame: the bore's point
    /// at the zero distance for a magnified optic; the point on the zeroed
    /// sight line at the parallax-free distance for a reflex sight.
    #[must_use]
    pub fn aim_point(&self, sight: &SightFrame, bore: &Bore) -> [f64; 3] {
        let zero = bore.at(self.zero_m);
        match self.kind {
            OpticKind::Magnified | OpticKind::Iron => zero,
            OpticKind::Reflex | OpticKind::Holographic => {
                let dir = normalise(sub(zero, sight.origin));
                add(sight.origin, scale(dir, self.parallax_free_m))
            }
        }
    }

    /// A magnified optic's reticle parallax (radians, true angle): how far a
    /// target at `distance` m moves against the reticle when the eye is
    /// `offset` m off the axis at the exit pupil. The offset is M times larger
    /// at the objective; the reticle is sharp at `parallax_free_m`. 0 for a
    /// reflex sight (see [`Self::parallax`]).
    #[must_use]
    pub fn magnified_parallax(&self, offset: f64, distance: f64) -> f64 {
        if self.kind != OpticKind::Magnified || distance.is_nan() || distance <= 0.0 || self.parallax_free_m.is_nan() || self.parallax_free_m <= 0.0 {
            return 0.0;
        }
        self.magnification * offset * (1.0 / self.parallax_free_m - 1.0 / distance)
    }

    /// The angle (radians) between the reticle's direction from `eye` and the
    /// direction to the point the bore and the zeroed line share at `distance`
    /// metres down range. 0 at the parallax-free distance for any eye.
    #[must_use]
    pub fn parallax(&self, sight: &SightFrame, bore: &Bore, eye: [f64; 3], distance: f64) -> f64 {
        let aim = self.aim_point(sight, bore);
        let line = normalise(sub(bore.at(self.zero_m), sight.origin));
        let target = add(sight.origin, scale(line, distance));
        let reticle_dir = match self.kind {
            // Afocal: the reticle is a fixed direction from the optic.
            OpticKind::Magnified | OpticKind::Iron => normalise(sub(aim, sight.origin)),
            OpticKind::Reflex | OpticKind::Holographic => normalise(sub(aim, eye)),
        };
        angle(reticle_dir, normalise(sub(target, eye)))
    }
}

/// A sight line in the weapon's frame: the `sight_line` socket's point, its
/// axis (+z of the socket) and its up (+y of the socket).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightFrame {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub up: [f64; 3],
}

impl SightFrame {
    /// The sight's right (the firer's right when the sight is upright).
    #[must_use]
    pub fn right(&self) -> [f64; 3] {
        normalise(cross(self.axis, self.up))
    }

    /// The eye for aiming: `relief` behind the socket on the axis, moved by
    /// `offset` (metres: right, up, back) in the sight's frame.
    #[must_use]
    pub fn eye(&self, relief: f64, offset: [f64; 3]) -> [f64; 3] {
        let r = self.right();
        add(
            add(add(self.origin, scale(self.axis, -(relief + offset[2]))), scale(r, offset[0])),
            scale(self.up, offset[1]),
        )
    }

    /// `p` (weapon frame) in the eye's frame: x right, y up, z forward, from `eye`.
    #[must_use]
    pub fn to_eye(&self, eye: [f64; 3], p: [f64; 3]) -> [f64; 3] {
        let d = sub(p, eye);
        [dot(d, self.right()), dot(d, self.up), dot(d, self.axis)]
    }
}

/// The bore: the muzzle socket's point and the barrel's direction (+z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bore {
    pub muzzle: [f64; 3],
    pub dir: [f64; 3],
}

impl Bore {
    /// The bore's straight line `distance` metres past the sight plane, from
    /// the muzzle (no drop: the zero is a straight-line zero).
    #[must_use]
    pub fn at(&self, distance: f64) -> [f64; 3] {
        add(self.muzzle, scale(self.dir, distance))
    }
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalise(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt().max(1e-12);
    scale(a, 1.0 / l)
}

fn angle(a: [f64; 3], b: [f64; 3]) -> f64 {
    let c = cross(a, b);
    dot(c, c).sqrt().atan2(dot(a, b))
}

/// The `optics` list of a mechanism document (none when absent).
///
/// # Errors
/// An entry that does not parse, by name.
pub fn optics(doc: &Value) -> Result<Vec<Optic>, String> {
    doc.get("optics").and_then(Value::as_array).map_or(&[][..], |l| l).iter().map(Optic::from_json).collect()
}
