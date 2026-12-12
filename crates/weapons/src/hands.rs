//! Hand actions: one human clip per action type, shared by every weapon of
//! that type.
//!
//! A human clip (`rack_handle`, `rack_slide`, `bolt_catch_press`,
//! `slide_release`, `mag_change_tactical`, `mag_change_empty`) carries an
//! `action` object in its clip set: named markers (`grab`, `pull`,
//! `release`, `seat`, `press`), the reach windows in which the hand's IK
//! holds a grip of the weapon, and the window in which the hand carries the
//! magazine. A clip in which the right hand leaves the pistol grip (the AK's
//! right-hand charge: the left hand holds the weapon by its handguard and the
//! clip keys the `weapon` bone so the weapon stays still) lists the right
//! hand's windows in `reach_right`: the clip's own keys put that hand on the
//! grip (no IK), and the gates measure it there. A grip is a purpose (`handle`, `magazine`, `release`); the
//! weapon's `.weapon` file maps each purpose to its own socket, and each
//! action kind to its clip. So the same clip fits a top charging handle and
//! a side one: the hand's IK target is the weapon's moving grab socket, the
//! moving part follows the mechanism curve timed by the markers, and the
//! hand rides it.
//!
//! The weapon events of an action come from the markers, by rule
//! ([`events`]); which reload to play comes from the state ([`reload_plan`]).

use std::collections::BTreeMap;

use genos_json::Value;

use crate::mechanism::Mechanism;
use crate::motion::HandTiming;
use crate::state::{Bolt, Chamber, Event, Outcome, WeaponState};

/// An action type a hand plays on a weapon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandKind {
    /// Pull the charging handle or the slide fully back and let it go.
    Rack,
    /// Press the bolt catch or the slide release: the held-open part runs forward.
    Release,
    /// A magazine change with a round chambered: no rack.
    MagTactical,
    /// A magazine change with the bolt held open; it ends with the bolt catch
    /// or slide release.
    MagEmpty,
}

impl HandKind {
    pub const ALL: [HandKind; 4] = [HandKind::Rack, HandKind::Release, HandKind::MagTactical, HandKind::MagEmpty];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            HandKind::Rack => "rack",
            HandKind::Release => "release",
            HandKind::MagTactical => "mag_tactical",
            HandKind::MagEmpty => "mag_empty",
        }
    }

    /// # Errors
    /// The name is not an action kind.
    pub fn parse(name: &str) -> Result<HandKind, String> {
        HandKind::ALL.into_iter().find(|k| k.name() == name).ok_or_else(|| format!("{name} is not a hand action; the hand actions are rack, release, mag_tactical, mag_empty"))
    }

    /// The markers the kind's events and timing need.
    #[must_use]
    pub fn needs(self) -> &'static [&'static str] {
        match self {
            HandKind::Rack | HandKind::Release => &["grab", "pull", "release"],
            HandKind::MagTactical => &["grab", "pull", "seat", "release"],
            HandKind::MagEmpty => &["grab", "pull", "seat", "press", "release"],
        }
    }
}

/// A window in which the hand's IK holds one grip of the weapon.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// The grip's purpose (`handle`, `magazine`, `release`).
    pub grip: String,
    /// The weight rises from 0 at `start` to 1 at `on`, holds, and falls from
    /// 1 at `off` to 0 at `end` (seconds in the clip, smoothstep ramps).
    pub start: f64,
    pub on: f64,
    pub off: f64,
    pub end: f64,
    /// The wrist in the grip socket's frame (m): the hand's own offset from
    /// the point it holds.
    pub wrist: [f64; 3],
    /// The hand's turn in the grip socket's frame (`[x, y, z, w]`, from the
    /// rest hand): the IK turns the hand to it by the window's weight, so a
    /// grip turned on another weapon turns the hand with it.
    pub hand: Option<[f64; 4]>,
}

/// Where a magazine that is out of the weapon and out of the hand sits: in
/// the pouch, on a bone of the character.
#[derive(Clone, Debug, PartialEq)]
pub struct Stow {
    /// The character's bone that carries the pouch.
    pub bone: String,
    /// The magazine role's transform in that bone's frame: translation (m)
    /// and turn (`[x, y, z, w]`, from the rest bone).
    pub trans: [f64; 3],
    pub rot: [f64; 4],
}

/// The `action` object of a human clip.
#[derive(Clone, Debug, PartialEq)]
pub struct HandClip {
    pub name: String,
    pub duration: f64,
    pub markers: Vec<(String, f64)>,
    pub reach: Vec<Reach>,
    /// The right hand's windows (`reach_right`): where the clip's own keys
    /// put the right wrist on a grip of the reference weapon. The IK does not
    /// move the right hand; the gates read these.
    pub reach_right: Vec<Reach>,
    /// Seconds in the clip between which the hand carries the magazine.
    pub carry: Option<(f64, f64)>,
    /// The pouch the magazines come from and go to (a magazine change).
    pub stow: Option<Stow>,
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn seconds(v: &Value, key: &str, markers: &[(String, f64)]) -> Result<f64, String> {
    match v.get(key) {
        Some(Value::String(m)) => markers.iter().find(|(n, _)| n == m).map(|(_, t)| *t).ok_or_else(|| format!("{key}: no marker {m}")),
        Some(x) => x.as_f64().ok_or_else(|| format!("{key} is seconds or a marker name")),
        None => Err(format!("{key} is seconds or a marker name")),
    }
}

impl HandClip {
    /// Read the `action` object of clip `name` (`duration` seconds long).
    ///
    /// # Errors
    /// A marker, a reach window or the carry is missing a field, a window's
    /// times do not rise, or a time is outside the clip.
    pub fn from_json(name: &str, duration: f64, action: &Value) -> Result<HandClip, String> {
        let at = |e: String| format!("clip {name} action: {e}");
        let mut markers = Vec::new();
        if let Some(Value::Object(pairs)) = action.get("markers") {
            for (k, v) in pairs {
                let t = v.as_f64().ok_or_else(|| at(format!("marker {k} is seconds")))?;
                if !(0.0..=duration).contains(&t) {
                    return Err(at(format!("marker {k} at {t} s is outside the clip (0 to {duration} s)")));
                }
                markers.push((k.clone(), t));
            }
        }
        markers.sort_by(|a, b| a.1.total_cmp(&b.1));
        let windows = |key: &str| -> Result<Vec<Reach>, String> {
            let mut reach = Vec::new();
            for r in action.get(key).and_then(Value::as_array).map_or(&[][..], |l| l) {
                let grip = r.get("grip").and_then(Value::as_str).ok_or_else(|| at("a reach names its grip".into()))?.to_owned();
                let one = |k: &str| seconds(r, k, &markers).map_err(|e| at(format!("reach {grip}: {e}")));
                let (start, on, off, end) = (one("start")?, one("on")?, one("off")?, one("end")?);
                if !(start <= on && on <= off && off <= end) {
                    return Err(at(format!("reach {grip}: start, on, off, end must rise ({start}, {on}, {off}, {end})")));
                }
                let wrist = match r.get("wrist").and_then(Value::as_array) {
                    None => [0.0; 3],
                    Some([x, y, z]) => [x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0), z.as_f64().unwrap_or(0.0)],
                    Some(_) => return Err(at(format!("reach {grip}: wrist is [x, y, z]"))),
                };
                let hand = match r.get("hand").and_then(Value::as_array) {
                    None => None,
                    Some([x, y, z, w]) => Some([x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0), z.as_f64().unwrap_or(0.0), w.as_f64().unwrap_or(1.0)]),
                    Some(_) => return Err(at(format!("reach {grip}: hand is [x, y, z, w]"))),
                };
                reach.push(Reach { grip, start, on, off, end, wrist, hand });
            }
            Ok(reach)
        };
        let reach = windows("reach")?;
        let reach_right = windows("reach_right")?;
        let carry = match action.get("carry") {
            None | Some(Value::Null) => None,
            Some(c) => Some((seconds(c, "from", &markers).map_err(|e| at(format!("carry: {e}")))?, seconds(c, "to", &markers).map_err(|e| at(format!("carry: {e}")))?)),
        };
        let stow = match action.get("stow") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let nums = |k: &str, n: usize| -> Result<Vec<f64>, String> {
                    let l = v.get(k).and_then(Value::as_array).filter(|l| l.len() == n).ok_or_else(|| at(format!("stow.{k} is {n} numbers")))?;
                    Ok(l.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
                };
                let (t, r) = (nums("trans", 3)?, nums("rot", 4)?);
                let bone = v.get("bone").and_then(Value::as_str).ok_or_else(|| at("stow.bone is a bone name".into()))?.to_owned();
                Some(Stow { bone, trans: [t[0], t[1], t[2]], rot: [r[0], r[1], r[2], r[3]] })
            }
        };
        Ok(HandClip { name: name.to_owned(), duration, markers, reach, reach_right, carry, stow })
    }

    /// The time of marker `name`.
    #[must_use]
    pub fn marker(&self, name: &str) -> Option<f64> {
        self.markers.iter().find(|(n, _)| n == name).map(|(_, t)| *t)
    }

    /// The reach windows that hold at `t`, each with its weight (0 to 1).
    /// Where two overlap (one falls as the next rises), the hand's target
    /// is their weighted mean, so it slides from one grip to the next.
    #[must_use]
    pub fn reaches_at(&self, t: f64) -> Vec<(&Reach, f64)> {
        self.reach
            .iter()
            .map(|r| {
                let w = if t < r.start || t > r.end {
                    0.0
                } else if t < r.on {
                    smooth((t - r.start) / (r.on - r.start).max(1e-6))
                } else if t <= r.off {
                    1.0
                } else {
                    1.0 - smooth((t - r.off) / (r.end - r.off).max(1e-6))
                };
                (r, w)
            })
            .filter(|(_, w)| *w > 0.0)
            .collect()
    }

    /// The hand carries the magazine at `t`.
    #[must_use]
    pub fn carries(&self, t: f64) -> bool {
        self.carry.is_some_and(|(a, b)| (a..b).contains(&t))
    }

    /// The clip has every marker `kind` needs.
    ///
    /// # Errors
    /// It names the first marker that is missing.
    pub fn check(&self, kind: HandKind) -> Result<(), String> {
        match kind.needs().iter().find(|m| self.marker(m).is_none()) {
            Some(m) => Err(format!("clip {} has no {m} marker, which a {} needs", self.name, kind.name())),
            None => Ok(()),
        }
    }
}

/// The weapon events of `kind`, at the clip's markers (seconds in the clip):
/// a rack at `grab` (the hand then holds the part to `release`); a release
/// at `pull` (the press); a magazine out at `grab` (the hand rides it down
/// to `pull`) and in at `seat` with `rounds`; the empty change's bolt catch
/// at `press`.
///
/// # Errors
/// The clip lacks a marker the kind needs.
pub fn events(kind: HandKind, clip: &HandClip, rounds: u16) -> Result<Vec<(f64, Event)>, String> {
    clip.check(kind)?;
    let m = |n: &str| clip.marker(n).unwrap_or(0.0);
    Ok(match kind {
        HandKind::Rack => vec![(m("grab"), Event::Rack)],
        HandKind::Release => vec![(m("pull"), Event::BoltCatchRelease)],
        HandKind::MagTactical => vec![(m("grab"), Event::MagOut), (m("seat"), Event::MagIn(rounds))],
        HandKind::MagEmpty => vec![(m("grab"), Event::MagOut), (m("seat"), Event::MagIn(rounds)), (m("press"), Event::BoltCatchRelease)],
    })
}

/// The rack's timing from the clip's markers, from the rack event at `grab`.
#[must_use]
pub fn timing(kind: HandKind, clip: &HandClip) -> Option<HandTiming> {
    if kind != HandKind::Rack {
        return None;
    }
    let grab = clip.marker("grab")?;
    Some(HandTiming { pull: clip.marker("pull")? - grab, release: clip.marker("release")? - grab })
}

/// What a reload plays from `state`: a tactical change with a round
/// chambered and the bolt forward (no rack); an empty change, which ends
/// with the bolt catch, when the bolt is held open; with the bolt forward on
/// an empty chamber, a magazine (when there is none, or it is empty) and
/// then a rack.
#[must_use]
pub fn reload_plan(state: &WeaponState) -> Vec<HandKind> {
    match (state.chamber, state.bolt) {
        (_, Bolt::LockedBack) => vec![HandKind::MagEmpty],
        (Chamber::Loaded, Bolt::Forward) => vec![HandKind::MagTactical],
        (Chamber::Empty | Chamber::Spent, Bolt::Forward) if state.mag.is_some_and(|n| n > 0) => vec![HandKind::Rack],
        (Chamber::Empty | Chamber::Spent, Bolt::Forward) => vec![HandKind::MagTactical, HandKind::Rack],
    }
}

/// How the character carries the weapon when it does not aim (`hands.carry`
/// in the `.weapon` file).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Carry {
    /// Both hands on it, across the body (a rifle: the diagonal low ready).
    #[default]
    TwoHands,
    /// The right hand alone, the arm at the side (a pistol); the character
    /// keeps its own idle, walk and run.
    OneHand,
}

impl Carry {
    /// # Errors
    /// The name is not `two_hands` or `one_hand`.
    pub fn parse(name: &str) -> Result<Carry, String> {
        match name {
            "two_hands" => Ok(Carry::TwoHands),
            "one_hand" => Ok(Carry::OneHand),
            other => Err(format!("hands.carry is two_hands or one_hand, not {other}")),
        }
    }

    /// The character animator's parameters that pick this carry: `hold`
    /// weights the two-handed carry layer and the off hand's IK, `side_hold`
    /// the one-handed arm layer.
    #[must_use]
    pub fn params(self) -> [(&'static str, f32); 2] {
        match self {
            Carry::TwoHands => [("hold", 1.0), ("side_hold", 0.0)],
            Carry::OneHand => [("hold", 0.0), ("side_hold", 1.0)],
        }
    }
}

/// A weapon's hand data (`hands` in the `.weapon` file): the human clip of
/// each action kind, the socket of each grip purpose, and the carry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hands {
    pub clips: Vec<(HandKind, String)>,
    pub grips: Vec<(String, String)>,
    pub carry: Carry,
}

impl Hands {
    /// # Errors
    /// An action kind is unknown or a value is not text.
    pub fn from_json(v: Option<&Value>) -> Result<Hands, String> {
        let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Hands::default()) };
        let mut out = Hands::default();
        if let Some(Value::Object(pairs)) = v.get("clips") {
            for (k, c) in pairs {
                out.clips.push((HandKind::parse(k)?, c.as_str().ok_or_else(|| format!("hands.clips.{k} is a clip name"))?.to_owned()));
            }
        }
        if let Some(Value::Object(pairs)) = v.get("grips") {
            for (k, s) in pairs {
                out.grips.push((k.clone(), s.as_str().ok_or_else(|| format!("hands.grips.{k} is a socket name"))?.to_owned()));
            }
        }
        if let Some(c) = v.get("carry").filter(|c| !c.is_null()) {
            out.carry = Carry::parse(c.as_str().ok_or("hands.carry is text")?)?;
        }
        Ok(out)
    }

    /// The human clip that plays `kind` on this weapon.
    #[must_use]
    pub fn clip(&self, kind: HandKind) -> Option<&str> {
        self.clips.iter().find(|(k, _)| *k == kind).map(|(_, c)| c.as_str())
    }

    /// The weapon's socket for grip purpose `grip`.
    #[must_use]
    pub fn socket(&self, grip: &str) -> Option<&str> {
        self.grips.iter().find(|(g, _)| g == grip).map(|(_, s)| s.as_str())
    }
}

/// The human clip of each action kind one weapon plays, resolved from its
/// `hands` map and the character's clip sets: what a server, the owner and a
/// remote client step a hand action with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandSet {
    pub clips: Vec<(HandKind, HandClip)>,
}

impl HandSet {
    /// Each kind `hands` names a clip for that `clips` has.
    #[must_use]
    pub fn resolve(hands: &Hands, clips: &BTreeMap<String, HandClip>) -> HandSet {
        HandSet { clips: hands.clips.iter().filter_map(|(k, name)| clips.get(name).map(|c| (*k, c.clone()))).collect() }
    }

    /// The clip that plays `kind`.
    #[must_use]
    pub fn get(&self, kind: HandKind) -> Option<&HandClip> {
        self.clips.iter().find(|(k, _)| *k == kind).map(|(_, c)| c)
    }
}

/// Step the hand action in `state` from after tick `from` to tick `to`:
/// each event at a marker of its clip whose tick is in `(from, to]`, in
/// order; at the clip's end the action ends, and a reload plan's rack
/// starts on that tick. Every client that has the state and the clip set
/// gets the same events. Returns each event with its tick and outcome.
pub fn advance(state: &mut WeaponState, mech: &Mechanism, set: &HandSet, from: u32, to: u32) -> Vec<(u32, Event, Outcome)> {
    let mut out = Vec::new();
    // A reload plan is two actions at most: a rack after a change.
    for _ in 0..3 {
        let Some(h) = state.hand else { break };
        let Some(clip) = set.get(h.kind) else {
            state.hand = None;
            break;
        };
        for (at, event) in events(h.kind, clip, mech.capacity).unwrap_or_default() {
            let t = h.start.saturating_add(mech.tick_at(at));
            if t > from && t <= to {
                out.push((t, event, state.apply(mech, event, t)));
            }
        }
        let end = h.start.saturating_add(mech.tick_at(clip.duration));
        if end > to {
            break;
        }
        state.hand = None;
        if !h.then_rack {
            break;
        }
        let event = Event::Hand(HandKind::Rack, false);
        out.push((end, event, state.apply(mech, event, end)));
    }
    out
}

/// The rack's timing of the hand action in `state` ([`timing`]): what the
/// motion of the pulled part needs, from the replicated state alone.
#[must_use]
pub fn timing_of(state: &WeaponState, set: &HandSet) -> Option<HandTiming> {
    let h = state.hand?;
    timing(h.kind, set.get(h.kind)?)
}

/// Apply `inputs` (tick, event) in tick order with the hand action stepped
/// between them ([`advance`]), from after tick `from` to tick `to`. An
/// input at tick `t` goes before the markers at `t`. The server, the
/// owner's prediction and its reconcile all step a weapon this way.
pub fn run(state: &mut WeaponState, mech: &Mechanism, set: &HandSet, from: u32, to: u32, inputs: &[(u32, Event)]) -> Vec<(u32, Event, Outcome)> {
    let mut sorted = inputs.to_vec();
    sorted.sort_by_key(|(t, _)| *t);
    let mut cursor = from;
    let mut out = Vec::new();
    for (t, event) in sorted.into_iter().filter(|(t, _)| *t <= to) {
        let before = t.saturating_sub(1);
        if before > cursor {
            out.extend(advance(state, mech, set, cursor, before));
            cursor = before;
        }
        out.push((t, event, state.apply(mech, event, t)));
    }
    out.extend(advance(state, mech, set, cursor, to));
    out
}
