//! The held weapon on a character: its mechanism plays on the character, and
//! the hands act on it (weapons phase 3).
//!
//! [`HeldWeapon`] is the game path. A game keeps one per character that holds
//! a weapon with a `.weapon` mechanism and calls, each animator tick:
//! [`HeldWeapon::pre_tick`] (the clock moves by the tick's seconds; the
//! weapon events of a playing hand action fire at its clip's markers; the
//! hand's IK target goes to the weapon's moving grab socket), then
//! [`genos_scene::animator::Animator::tick`], then [`HeldWeapon::post_tick`]
//! with the model-space joint frames (the magazine goes into the hand; a
//! shot's casing leaves the port). [`HeldWeapon::part_frames`] gives each
//! role bone's frame for drawing.
//!
//! A hand action plays one human clip per action type on the animator's
//! one-shot layer [`ACTION_LAYER`]; the clip's `action` object (markers,
//! reach windows, carry) comes from its clip set
//! ([`crate::rig_bridge::clip_actions`]). The weapon maps the action kind
//! to its clip and each grip purpose to its socket (`hands` in the
//! `.weapon` file), so one clip fits every weapon of a kind.
//!
//! The viewer keeps one per open character (by document name), ticks it
//! with the viewer's animator, adds the role bones, casings and the flash
//! as joints of the snapshot ([`crate::held::dress`]), and takes the Weapon
//! drawer's and MCP's commands ([`command`]).

use std::collections::BTreeMap;
use std::path::Path;

use genos_mcp::json::{array, bool as flag, float, int, object, string, Value};
use genos_meshkernel::Mesh;
use genos_scene::animator::Animator;
use genos_scene::attach::Frame;
use genos_scene::{Quat, Vec3};
use genos_weapons::casing::{self, Casing};
use genos_weapons::hands::{self, HandClip, HandKind};
use genos_weapons::motion::{self, HandTiming, Rigid};
use genos_weapons::state::{Bolt, Chamber, Event, Outcome, WeaponState};
use genos_weapons::{Action, Mechanism, Role};

/// The animator's one-shot layer that plays the human action clips.
pub const ACTION_LAYER: &str = "action";
/// The animator parameter that weights the action hand's IK.
pub const REACH: &str = "reach";
/// The animator socket the action hand's IK reaches for.
pub const GRIP_TARGET: &str = "action_grip";
/// The animator parameter of the recoil layer.
pub const FIRE_PARAM: &str = "firing";
/// The hand that acts on the weapon (the right hand holds the grip).
pub const ACTION_HAND: &str = "hand_l";
/// Seconds the recoil parameter stays up after a shot.
const FIRE_HOLD: f64 = 0.1;
/// Casings drawn at once, per weapon.
pub const CASINGS: usize = 4;
/// Seconds over which a carried magazine eases onto its seat at the end of the carry.
pub const CARRY_BLEND: f64 = 0.15;
/// Seconds the muzzle-flash marker shows after a shot.
const FLASH_SECONDS: f64 = 0.03;

/// A rigid transform as a frame.
#[must_use]
pub fn frame_of(r: Rigid) -> Frame {
    let f = genos_math::f32_from_f64;
    Frame::new(Quat::new(f(r.rot[0]), f(r.rot[1]), f(r.rot[2]), f(r.rot[3])), Vec3::new(f(r.trans[0]), f(r.trans[1]), f(r.trans[2])))
}

/// A frame as a rigid transform.
#[must_use]
pub fn rigid_of(f: Frame) -> Rigid {
    let q = f.rotation;
    Rigid { rot: [f64::from(q.x), f64::from(q.y), f64::from(q.z), f64::from(q.w)], trans: [f64::from(f.translation.x), f64::from(f.translation.y), f64::from(f.translation.z)] }
}

/// The frame a dual quaternion `(real, dual)` (`[x, y, z, w]` each) moves by.
#[must_use]
pub fn frame_of_dq(dq: [[f32; 4]; 2]) -> Frame {
    let [real, dual] = dq;
    let (dx, dy, dz, dw) = (dual[0], dual[1], dual[2], dual[3]);
    let (rx, ry, rz, rw) = (-real[0], -real[1], -real[2], real[3]);
    // The translation is 2 dual conj(real).
    let t = Vec3::new(2.0 * (dw * rx + dx * rw + dy * rz - dz * ry), 2.0 * (dw * ry - dx * rz + dy * rw + dz * rx), 2.0 * (dw * rz + dx * ry - dy * rx + dz * rw));
    Frame::new(Quat::new(real[0], real[1], real[2], real[3]), t)
}

/// The dual quaternion of a frame, as the viewer's skinning reads it.
#[must_use]
pub fn dq_of_frame(f: Frame) -> [[f32; 4]; 2] {
    let [q, d] = rigid_of(f).dual_quat();
    [q.map(genos_math::f32_from_f64), d.map(genos_math::f32_from_f64)]
}

/// A socket of the weapon document: its bone and its frame in the weapon's
/// frame at rest.
#[derive(Clone, Debug)]
struct WeaponSocket {
    name: String,
    bone: Option<String>,
    frame: Rigid,
}

fn socket_rigid(s: &genos_meshkernel::links::Socket) -> Rigid {
    let q = crate::rig_bridge::euler_quat(s.rotation);
    Rigid { rot: [q[1], q[2], q[3], q[0]], trans: s.position }
}

/// Compose two rigid transforms: `a` after `b`.
fn then(a: Rigid, b: Rigid) -> Rigid {
    rigid_of(frame_of(a).then(frame_of(b)))
}

/// A hand action playing.
#[derive(Clone, Debug)]
struct Playing {
    kind: HandKind,
    clip: HandClip,
    /// The weapon clock when the clip started.
    start: f64,
    events: Vec<(f64, Event)>,
    next: usize,
    carried: bool,
    /// Started between ticks: the clip's time 0 is the next tick's.
    fresh: bool,
    /// A magazine was in when it started: with none, there is nothing to strip.
    had_mag: bool,
}

/// One probe line per tick of a hand action: what the action hand reaches
/// for and how hard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reaching {
    pub grip: Option<String>,
    pub weight: f64,
    /// The heaviest window's own weight: 1 while the hand holds one grip alone.
    pub hold: f64,
    /// The wrist target in the weapon's frame (m).
    pub target: Option<[f64; 3]>,
}

/// A held weapon with a mechanism, on one character.
#[derive(Clone, Debug)]
pub struct HeldWeapon {
    pub mech: Mechanism,
    pub state: WeaponState,
    /// Seconds on the weapon's clock.
    pub now: f64,
    /// The animator slot of the joint that holds the weapon, and the weapon's frame on it.
    pub joint: usize,
    pub local: Frame,
    /// The animator slot of the action hand.
    pub hand: Option<usize>,
    sockets: Vec<WeaponSocket>,
    clips: BTreeMap<String, HandClip>,
    playing: Option<Playing>,
    /// Inside `pre_tick` (after the clock moved): a start's time 0 is this tick's.
    ticking: bool,
    /// The rest of a reload plan.
    plan: Vec<HandKind>,
    /// The magazine's frame in the hand's frame while the hand carries it.
    carry: Option<Frame>,
    carry_pending: bool,
    pub casings: Vec<Casing>,
    flash: Option<f64>,
    /// Shots started this tick, for their casings: (shot count, weapon seconds).
    fired: Vec<(u32, f64)>,
    fire_until: f64,
    fire_on: bool,
    /// Deferred events (a burst): weapon tick and event.
    queue: Vec<(u32, Event)>,
    /// Parts held at a value (the drawer's sliders).
    pub overrides: Vec<(Role, f64)>,
    pub reaching: Reaching,
    pub log: Vec<String>,
}

impl HeldWeapon {
    /// A loaded weapon held on animator slot `joint` at `local`, its sockets
    /// read from its mesh document `doc`, acting with the human clips `clips`.
    #[must_use]
    pub fn new(mech: Mechanism, doc: &Mesh, joint: usize, local: Frame, hand: Option<usize>, clips: BTreeMap<String, HandClip>) -> HeldWeapon {
        let sockets = doc.links.sockets.iter().map(|s| WeaponSocket { name: s.name.clone(), bone: s.bone.clone(), frame: socket_rigid(s) }).collect();
        HeldWeapon {
            state: WeaponState::loaded(&mech),
            mech,
            now: 0.0,
            joint,
            local,
            hand,
            sockets,
            clips,
            playing: None,
            ticking: false,
            plan: Vec::new(),
            carry: None,
            carry_pending: false,
            casings: Vec::new(),
            flash: None,
            fired: Vec::new(),
            fire_until: 0.0,
            fire_on: false,
            queue: Vec::new(),
            overrides: Vec::new(),
            reaching: Reaching::default(),
            log: Vec::new(),
        }
    }

    /// The hand action playing, and its clip time.
    #[must_use]
    pub fn action(&self) -> Option<(HandKind, &str, f64)> {
        self.playing.as_ref().map(|p| (p.kind, p.clip.name.as_str(), self.now - p.start))
    }

    /// The rack's timing from the playing clip's markers.
    #[must_use]
    pub fn timing(&self) -> Option<HandTiming> {
        let p = self.playing.as_ref()?;
        let t = hands::timing(p.kind, &p.clip)?;
        // The rack event fired at the grab marker: the timing counts from there.
        Some(t)
    }

    /// Every rigged role's value now.
    #[must_use]
    pub fn values(&self) -> Vec<(Role, f64)> {
        motion::role_values_timed(&self.mech, &self.state, self.now, &self.overrides, self.timing())
    }

    /// As [`HeldWeapon::values`], not held inside each part's travel: the travel gate reads these.
    #[must_use]
    pub fn values_unclamped(&self) -> Vec<(Role, f64)> {
        motion::role_values_timed_unclamped(&self.mech, &self.state, self.now, &self.overrides, self.timing())
    }

    fn tick(&self) -> u32 {
        self.mech.tick_at(self.now)
    }

    fn note(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > 8 {
            self.log.remove(0);
        }
    }

    fn apply(&mut self, event: Event, tick: u32) -> Outcome {
        let out = self.state.apply(&self.mech, event, tick);
        if out == Outcome::Started(Action::Fire) {
            self.fired.push((self.state.shots, f64::from(tick) / f64::from(self.mech.tick_hz)));
        }
        self.note(format!("{event:?} -> {out:?}"));
        out
    }

    /// A rigged role's transform now.
    fn role_rigid(&self, values: &[(Role, f64)], bone: &str) -> Rigid {
        self.mech.roles.iter().find(|r| r.bone == bone).map_or(Rigid::IDENTITY, |rig| motion::rig_transform(rig, values.iter().find(|(r, _)| *r == rig.role).map_or(rig.rest, |(_, v)| *v)))
    }

    /// A socket's frame now, in the weapon's frame: its bone's transform after its rest frame.
    fn socket_now(&self, values: &[(Role, f64)], name: &str) -> Option<Rigid> {
        let s = self.sockets.iter().find(|s| s.name == name)?;
        let moved = s.bone.as_deref().map_or(Rigid::IDENTITY, |b| self.role_rigid(values, b));
        Some(then(moved, s.frame))
    }

    /// A socket of the weapon document: its bone and its frame at rest, in the weapon's frame.
    #[must_use]
    pub fn socket(&self, name: &str) -> Option<(Option<&str>, Rigid)> {
        self.sockets.iter().find(|s| s.name == name).map(|s| (s.bone.as_deref(), s.frame))
    }

    /// The human clip of each name the character's clip sets give.
    #[must_use]
    pub fn clips(&self) -> &BTreeMap<String, HandClip> {
        &self.clips
    }

    /// The wrist target for grip purpose `grip` with the clip's wrist offset, in the weapon's frame now.
    #[must_use]
    pub fn grip_target(&self, grip: &str, wrist: [f64; 3]) -> Option<[f64; 3]> {
        let socket = self.mech.hands.socket(grip)?;
        Some(self.socket_now(&self.values(), socket)?.apply(wrist))
    }

    /// Start hand action `kind` on `animator` now.
    ///
    /// # Errors
    /// A hand action or a weapon action is playing, the weapon names no clip
    /// for the kind (or the animator does not have it), the clip lacks a
    /// marker, or the state refuses it (a release with the bolt forward).
    pub fn start(&mut self, kind: HandKind, animator: &mut Animator) -> Result<String, String> {
        // A plan's next action starts on the tick the last one ends: the layer may still be playing its last tick.
        if self.playing.is_some() || (animator.busy(ACTION_LAYER) && !self.ticking) {
            return Err("busy: a hand action is playing".into());
        }
        if self.state.busy(&self.mech, self.tick()) {
            return Err("busy: the weapon's action is playing".into());
        }
        let locked = self.state.bolt == Bolt::LockedBack;
        match kind {
            HandKind::Release if !locked => return Err("refused: bolt_forward (the bolt is not held open)".into()),
            HandKind::MagEmpty if !locked => return Err("refused: bolt_forward (an empty change ends with the bolt catch)".into()),
            _ => {}
        }
        let name = self.mech.hands.clip(kind).ok_or_else(|| format!("{} names no clip for {} (hands.clips)", self.mech.name, kind.name()))?.to_owned();
        let clip = self.clips.get(&name).cloned().ok_or_else(|| format!("no clip {name} with an action object in the character's clip sets"))?;
        let events = hands::events(kind, &clip, self.mech.capacity)?;
        animator.play(ACTION_LAYER, &name)?;
        self.note(format!("hand {} ({name})", kind.name()));
        self.playing = Some(Playing { kind, clip, start: self.now, events, next: 0, carried: false, fresh: !self.ticking, had_mag: self.state.mag.is_some() });
        Ok(name)
    }

    /// Start the reload the state needs ([`hands::reload_plan`]); the rest of
    /// the plan plays after it.
    ///
    /// # Errors
    /// As [`HeldWeapon::start`].
    pub fn reload(&mut self, animator: &mut Animator) -> Result<String, String> {
        let mut plan = hands::reload_plan(&self.state);
        if plan.is_empty() {
            return Err("nothing to reload".into());
        }
        let first = plan.remove(0);
        let name = self.start(first, animator)?;
        self.plan = plan;
        Ok(name)
    }

    /// Pull the trigger `count` times (a semi detent lets it go between).
    pub fn fire(&mut self, count: u32) -> Outcome {
        let tick = self.tick();
        let cycle = self.mech.ticks(self.mech.cycle.seconds) + 1;
        let auto = self.mech.detents.get(usize::from(self.state.selector)).is_some_and(|d| d.auto);
        let gap = if auto { self.mech.tick_at(60.0 / self.mech.cycle.rate_rpm.max(1.0)).max(cycle) } else { self.mech.tick_at(0.15).max(cycle + 1) };
        if self.playing.is_some() {
            return Outcome::Refused(genos_weapons::state::Refusal::Busy);
        }
        let out = self.apply(Event::Fire, tick);
        let count = count.clamp(1, 60);
        for k in 1..count {
            let at = tick + gap * k;
            if !auto {
                self.queue.push((at - 1, Event::TriggerRelease));
            }
            self.queue.push((at, Event::Fire));
        }
        self.queue.push((tick + gap * (count - 1) + cycle, Event::TriggerRelease));
        out
    }

    /// Step one animator tick of `dt` seconds, before the animator's tick.
    pub fn pre_tick(&mut self, animator: &mut Animator, dt: f64) {
        self.now += dt.max(0.0);
        self.ticking = true;
        let tick = self.tick();
        self.queue.sort_by_key(|(t, _)| *t);
        while self.queue.first().is_some_and(|(t, _)| *t <= tick) {
            let (t, e) = self.queue.remove(0);
            self.apply(e, t);
        }
        let mut finished = false;
        if let Some(mut p) = self.playing.take() {
            if std::mem::take(&mut p.fresh) {
                // The animator plays the clip from this tick: the clip's time 0.
                p.start = self.now;
            }
            let t = self.now - p.start;
            while let Some(&(at, event)) = p.events.get(p.next).filter(|(at, _)| *at <= t + 1e-9) {
                let tick = self.mech.tick_at(p.start + at);
                self.apply(event, tick);
                p.next += 1;
            }
            let carried = p.clip.carries(t);
            if carried && !p.carried && p.had_mag {
                self.carry_pending = true;
            } else if !carried && p.carried {
                self.carry = None;
            }
            p.carried = carried;
            finished = t >= p.clip.duration;
            self.playing = Some(p);
        }
        self.reaching = Reaching::default();
        if let Some(p) = self.playing.as_ref() {
            let t = self.now - p.start;
            // Each window's target; past its `off` the hand has let go, so its
            // target stays where the grip was then (the part springs on alone).
            let mut sum = [0.0; 3];
            let (mut total, mut best) = (0.0, (0.0, None));
            let strip_end = p.clip.marker("pull").unwrap_or(0.0);
            for (r, w) in p.clip.reaches_at(t) {
                if r.grip == "magazine" && !p.had_mag && r.off <= strip_end {
                    continue;
                }
                let at = if t > r.off { p.start + r.off } else { self.now };
                let Some(socket) = self.mech.hands.socket(&r.grip) else { continue };
                let values = motion::role_values_timed(&self.mech, &self.state, at, &self.overrides, self.timing());
                let Some(target) = self.socket_now(&values, socket).map(|s| s.apply(r.wrist)) else { continue };
                for k in 0..3 {
                    sum[k] += target[k] * w;
                }
                total += w;
                if w > best.0 {
                    best = (w, Some(r.grip.clone()));
                }
            }
            if total > 0.0 {
                let target = sum.map(|c| c / total);
                let f = genos_math::f32_from_f64;
                animator.set_socket(GRIP_TARGET, self.joint, self.local.point(Vec3::new(f(target[0]), f(target[1]), f(target[2]))));
                self.reaching = Reaching { grip: best.1, weight: total.min(1.0), hold: best.0, target: Some(target) };
            }
        }
        let _ = animator.set(REACH, genos_math::f32_from_f64(self.reaching.weight));
        if finished {
            self.playing = None;
            self.carry = None;
            self.carry_pending = false;
            if !self.plan.is_empty() {
                let next = self.plan.remove(0);
                if let Err(e) = self.start(next, animator) {
                    self.note(format!("hand {}: {e}", next.name()));
                    self.plan.clear();
                }
            }
        }
        if !self.fired.is_empty() {
            self.fire_until = self.now + FIRE_HOLD;
        }
        let firing = self.now < self.fire_until;
        if firing != self.fire_on {
            let _ = animator.set(FIRE_PARAM, if firing { 1.0 } else { 0.0 });
            self.fire_on = firing;
        }
        self.ticking = false;
    }

    /// The weapon's frame in model space, from the joints' model-space frames.
    #[must_use]
    pub fn world(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        let (rotation, translation) = frames.get(self.joint).copied()?;
        Some(Frame { rotation, translation }.then(self.local))
    }

    /// After the animator's tick, with its model-space joint frames: the
    /// magazine goes into the hand, a shot's casing leaves the port.
    pub fn post_tick(&mut self, frames: &[(Quat, Vec3)]) {
        let Some(world) = self.world(frames) else { return };
        let values = self.values();
        if std::mem::take(&mut self.carry_pending) {
            if let (Some(hand), Some(rig)) = (self.hand.and_then(|h| frames.get(h).copied()), self.mech.rig(Role::Magazine)) {
                let mag = world.then(frame_of(self.role_rigid(&values, &rig.bone.clone())));
                self.carry = Some(Frame { rotation: hand.0, translation: hand.1 }.inverse().then(mag));
            }
        }
        let port_name = self.mech.ejection.socket.clone();
        let port = self.socket_now(&values, &port_name).map_or(self.mech.park, |r| r.trans);
        let w = rigid_of(world);
        for (shot, at) in std::mem::take(&mut self.fired) {
            let c = casing::spawn(&self.mech, port, shot, at + self.mech.cycle.seconds * self.mech.cycle.eject_at);
            self.casings.push(Casing { pos: w.apply(c.pos), vel: w.turn(c.vel), axis: w.turn(c.axis), ..c });
            if self.casings.len() > CASINGS {
                self.casings.remove(0);
            }
            self.flash = Some(at);
        }
    }

    /// Each role bone's frame in model space (the weapon's frame, moved by
    /// the role), from the joints' model-space frames. The magazine rides
    /// the hand while the hand carries it, and over the carry's last
    /// [`CARRY_BLEND`] seconds it eases onto its place in the weapon.
    #[must_use]
    pub fn part_frames(&self, frames: &[(Quat, Vec3)]) -> Vec<(String, Frame)> {
        let Some(world) = self.world(frames) else { return Vec::new() };
        let values = self.values();
        let hand = self.hand.and_then(|h| frames.get(h).copied());
        let seated = self.playing.as_ref().and_then(|p| p.clip.carry.map(|(_, to)| (self.now - p.start - (to - CARRY_BLEND)) / CARRY_BLEND)).map_or(0.0, |x| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        });
        self.mech
            .roles
            .iter()
            .map(|rig| {
                let mut f = world.then(frame_of(self.role_rigid(&values, &rig.bone)));
                if let (Role::Magazine, Some(carry), Some((q, t))) = (rig.role, self.carry, hand) {
                    let held = Frame { rotation: q, translation: t }.then(carry);
                    let w = genos_math::f32_from_f64(seated);
                    f = Frame::new(held.rotation.slerp(f.rotation, w), held.translation + (f.translation - held.translation) * w);
                }
                (rig.bone.clone(), f)
            })
            .collect()
    }

    /// The live casings now: index and the transform that moves a casing
    /// built at `park` (model space) to where it is.
    #[must_use]
    pub fn casing_frames(&self, park: [f64; 3]) -> Vec<(usize, Frame)> {
        self.casings.iter().enumerate().filter_map(|(k, c)| casing::at(c, 0.0, self.now).map(|at| (k, frame_of(casing::transform(c, &at, park))))).collect()
    }

    /// The muzzle flash shows now.
    #[must_use]
    pub fn flashing(&self) -> bool {
        self.flash.is_some_and(|t| (0.0..FLASH_SECONDS).contains(&(self.now - t)))
    }

    /// The muzzle socket's point in the weapon's frame.
    #[must_use]
    pub fn muzzle(&self) -> [f64; 3] {
        let name = self.mech.socket("muzzle").unwrap_or("muzzle").to_owned();
        self.sockets.iter().find(|s| s.name == name).map_or(self.mech.park, |s| s.frame.trans)
    }

    /// Back to a loaded weapon at rest, nothing playing.
    pub fn reset(&mut self) {
        self.state = WeaponState::loaded(&self.mech);
        self.playing = None;
        self.plan.clear();
        self.carry = None;
        self.carry_pending = false;
        self.casings.clear();
        self.flash = None;
        self.fired.clear();
        self.queue.clear();
        self.overrides.clear();
    }

    /// The state as the viewer's `weapon` reply gives it.
    #[must_use]
    pub fn state_json(&self, outcome: Option<String>) -> Value {
        let values = self.values();
        let s = &self.state;
        let chamber = match s.chamber {
            Chamber::Empty => "empty",
            Chamber::Loaded => "loaded",
            Chamber::Spent => "spent",
        };
        object([
            ("weapon", string(self.mech.name.clone())),
            ("held", flag(true)),
            ("clip", string(genos_scene::ANIMATOR_CLIP)),
            ("mag", s.mag.map_or(Value::Null, |n| int(i64::from(n)))),
            ("capacity", int(i64::from(self.mech.capacity))),
            ("chamber", string(chamber)),
            ("bolt", string(if s.bolt == Bolt::LockedBack { "locked_back" } else { "forward" })),
            ("selector", string(self.mech.detents.get(usize::from(s.selector)).map_or("?", |d| d.name.as_str()))),
            ("reload", string(hands::reload_plan(s).first().map_or("none", |k| k.name()))),
            ("hand", self.action().map_or(Value::Null, |(k, clip, t)| object([("kind", string(k.name())), ("clip", string(clip)), ("time", float((t * 1e4).round() / 1e4))]))),
            ("reach", object([("grip", self.reaching.grip.clone().map_or(Value::Null, string)), ("weight", float((self.reaching.weight * 1e4).round() / 1e4))])),
            ("shots", int(i64::from(s.shots))),
            ("time", float(self.now)),
            ("casings", int(i64::try_from(self.casings.iter().filter(|c| casing::at(c, 0.0, self.now).is_some()).count()).unwrap_or(0))),
            ("actions", array(["fire", "empty", "reload", "rack", "release", "selector", "reset"].into_iter().map(string).collect())),
            (
                "roles",
                array(
                    self.mech
                        .roles
                        .iter()
                        .map(|r| {
                            let v = values.iter().find(|(x, _)| *x == r.role).map_or(r.rest, |(_, v)| *v);
                            object([
                                ("role", string(r.role.name())),
                                ("value", float((v * 1e6).round() / 1e6)),
                                ("min", float(r.travel[0])),
                                ("max", float(r.travel[1])),
                                ("unit", string(if r.motion == genos_weapons::Motion::Slide { "m" } else { "deg" })),
                                ("held", flag(self.overrides.iter().any(|(x, _)| *x == r.role))),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("outcome", outcome.map_or(Value::Null, string)),
            ("log", array(self.log.iter().cloned().map(string).collect())),
        ])
    }
}

// ---------------------------------------------------------------------------
// The viewer's held weapons, by document.

/// A command from the drawer or MCP, run on the next tick (where the animator is).
#[derive(Clone, Debug)]
enum Command {
    Hand(HandKind),
    Reload,
    Fire(u32),
    Empty,
    Selector(Option<String>),
    Reset,
}

/// A joint the viewer adds to a character's snapshot for a held weapon.
#[derive(Clone, Debug)]
pub struct Extra {
    pub slot: String,
    pub option: String,
    pub kind: ExtraKind,
    /// The character's bone (document index) that holds the weapon.
    pub holder: usize,
    /// The weapon's frame in the character's rest pose.
    pub rest: Frame,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExtraKind {
    /// A role bone of the weapon document.
    Role(String),
    /// A pooled casing, built at the mechanism's park point.
    Casing(usize, [f64; 3]),
    /// The muzzle-flash marker, built at the park point.
    Flash([f64; 3]),
}

#[derive(Default)]
struct Run {
    weapon: Option<(String, HeldWeapon)>,
    pending: Vec<Command>,
    extra: Vec<Extra>,
    /// After the last pose: each role bone's model frame, the casings and the flash.
    parts: Vec<(String, Frame)>,
    casings: Vec<(usize, Frame)>,
    flash: Option<Frame>,
    /// The weapon's frame in model space after the last pose.
    world: Option<Frame>,
}

static RUNS: std::sync::Mutex<BTreeMap<String, Run>> = std::sync::Mutex::new(BTreeMap::new());

fn runs() -> std::sync::MutexGuard<'static, BTreeMap<String, Run>> {
    RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The mechanism under `root/assets/weapons/` (or `assets/test/weapons/`)
/// whose mesh is the document with key `key`.
#[must_use]
pub fn mechanism_for(root: &Path, key: &str) -> Option<Mechanism> {
    let mut paths = Vec::new();
    for dir in ["assets/weapons", "assets/test/weapons"] {
        let Ok(found) = std::fs::read_dir(root.join(dir)) else { continue };
        paths.extend(found.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "weapon")));
    }
    paths.sort();
    paths.into_iter().find_map(|p| Mechanism::parse(&std::fs::read_to_string(&p).ok()?).ok().filter(|m| m.mesh_key.as_deref() == Some(key)))
}

const BRASS: [f32; 3] = [0.72, 0.52, 0.2];
const FLASH_COLOUR: [f32; 3] = [1.0, 0.78, 0.3];

/// Add a held weapon's joints to the character's snapshot: one per role bone
/// of its document (at the bone's rest head), then the pooled casings and the
/// flash, built at the mechanism's park point and drawn as faces of the
/// option. `place` is the weapon's frame in the character's rest pose,
/// `holder` the character's bone that holds it. Returns the weapon
/// document's role bone to snapshot joint, for the vertices bound to it.
#[expect(clippy::too_many_arguments, reason = "the snapshot, the weapon and where it sits; one call site")]
pub fn dress_weapon(snapshot: &mut genos_scene::MeshSnapshot, mech: &Mechanism, doc: &Mesh, slot: &str, option: &str, holder: u16, place: Frame, extra: &mut Vec<Extra>, faces: &mut Vec<u32>) -> BTreeMap<String, u16> {
    let narrow = genos_math::f32_from_f64;
    let v3 = |at: [f64; 3]| Vec3::new(narrow(at[0]), narrow(at[1]), narrow(at[2]));
    let mut joints = BTreeMap::new();
    let mut add = |snapshot: &mut genos_scene::MeshSnapshot, joint: Extra, at: Vec3| -> u16 {
        let head = place.point(at);
        snapshot.bones.push(genos_scene::SnapshotBone { name: extra_name(&joint), head: [head.x, head.y, head.z], tail: None, parent: None });
        extra.push(joint);
        u16::try_from(snapshot.bones.len() - 1).unwrap_or(u16::MAX)
    };
    for rig in &mech.roles {
        let Some(bone) = doc.model.bones.iter().find(|b| b.name == rig.bone) else { continue };
        let role = Extra { slot: slot.to_owned(), option: option.to_owned(), kind: ExtraKind::Role(rig.bone.clone()), holder: usize::from(holder), rest: place };
        let joint = add(snapshot, role, v3(bone.position));
        joints.insert(rig.bone.clone(), joint);
    }
    let park = mech.park;
    snapshot.held_maps.push(genos_scene::SnapshotMaps::default());
    let set = u16::try_from(snapshot.held_maps.len()).unwrap_or(u16::MAX);
    snapshot.face_maps.resize(snapshot.faces.len(), 0);
    let (len, radius) = (mech.ejection.length, mech.ejection.radius);
    for k in 0..CASINGS {
        let case = Extra { slot: slot.to_owned(), option: option.to_owned(), kind: ExtraKind::Casing(k, park), holder: usize::from(holder), rest: place };
        let joint = add(snapshot, case, v3(park));
        // An eight-sided case along the bore, centred on the park point.
        let ring: Vec<[f64; 2]> = (0..8).map(|i| (std::f64::consts::TAU * f64::from(i) / 8.0).sin_cos()).map(|(s, c)| [c * radius, s * radius]).collect();
        let mut verts = Vec::new();
        for z in [-len * 0.5, len * 0.5] {
            verts.extend(ring.iter().map(|r| place.point(v3([park[0] + r[0], park[1] + r[1], park[2] + z]))));
        }
        let mut shape: Vec<Vec<usize>> = (0..8).map(|i| vec![i, (i + 1) % 8, 8 + (i + 1) % 8, 8 + i]).collect();
        shape.push((0..8).rev().collect());
        shape.push((8..16).collect());
        append_shape(snapshot, joint, &verts, &shape, BRASS, set, faces);
    }
    let flash = Extra { slot: slot.to_owned(), option: option.to_owned(), kind: ExtraKind::Flash(park), holder: usize::from(holder), rest: place };
    let joint = add(snapshot, flash, v3(park));
    // Two crossed fins along the bore: half width and length, m.
    let (half, long) = (0.009, 0.03);
    let [px, py, pz] = park;
    let verts: Vec<Vec3> = [
        [px - half, py, pz], [px + half, py, pz], [px + half * 0.3, py, pz + long], [px - half * 0.3, py, pz + long],
        [px, py - half, pz], [px, py + half, pz], [px, py + half * 0.3, pz + long], [px, py - half * 0.3, pz + long],
    ]
    .into_iter()
    .map(|corner| place.point(v3(corner)))
    .collect();
    let shape = vec![vec![0, 1, 2, 3], vec![3, 2, 1, 0], vec![4, 5, 6, 7], vec![7, 6, 5, 4]];
    append_shape(snapshot, joint, &verts, &shape, FLASH_COLOUR, set, faces);
    joints
}

/// Append a shape (vertices in the snapshot's rest frame) skinned whole to `joint`.
fn append_shape(snapshot: &mut genos_scene::MeshSnapshot, joint: u16, verts: &[Vec3], shape: &[Vec<usize>], color: [f32; 3], set: u16, faces: &mut Vec<u32>) {
    let base = snapshot.positions.len();
    for v in verts {
        snapshot.positions.push([v.x, v.y, v.z]);
        snapshot.weights.push(Some((u32::from(joint), 1.0)));
        snapshot.skin_influences.push(([joint, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
    }
    for face in shape {
        faces.push(u32::try_from(snapshot.faces.len()).unwrap_or(u32::MAX));
        snapshot.faces.push(face.iter().filter_map(|i| u32::try_from(base + i).ok()).collect());
        snapshot.face_maps.push(set);
        if !snapshot.face_colors.is_empty() {
            snapshot.face_colors.push(Some(color));
        }
        if !snapshot.face_uvs.is_empty() {
            snapshot.face_uvs.push(Vec::new());
        }
    }
}

/// Record the joints `crate::held::dress` added for document `name`.
pub fn set_extra(name: &str, extra: Vec<Extra>) {
    let mut all = runs();
    let run = all.entry(name.to_owned()).or_default();
    run.extra = extra;
}

/// The viewer's animator for `name` was built again: hold the worn weapon
/// option of slot `weapon` (when a mechanism drives it) on its joint, with
/// the human clips of the clip sets. Commands sent before carry over.
pub fn begin(name: &str, mesh: &Mesh, rig: &crate::rig_bridge::Rig, worn: &BTreeMap<String, String>) {
    let root = genos_scene_lib::repo_root();
    let found = crate::held::held_meshes(mesh, &root).0.into_iter().find(|h| h.slot == crate::held::HOLD_SOCKET && crate::held::worn(name, mesh, &h.slot).as_deref() == Some(h.option.as_str()));
    let made = found.and_then(|held| {
        let key = held.mesh.links.key.as_ref()?.as_str().to_owned();
        let mechanism = mechanism_for(&root, &key)?;
        let joint = *rig.slot.get(&held.bone)?;
        let clips = crate::rig_bridge::clip_actions(mesh, &root, worn);
        Some((held.option.clone(), HeldWeapon::new(mechanism, &held.mesh, joint, held.attachment.local, rig.slot.get(ACTION_HAND).copied(), clips)))
    });
    let mut all = runs();
    let run = all.entry(name.to_owned()).or_default();
    run.weapon = made;
    run.parts.clear();
    run.casings.clear();
    run.flash = None;
}

/// Before animator tick: run the commands, then step the held weapon.
pub fn pre_tick(name: &str, animator: &mut Animator, dt: f64) {
    let mut all = runs();
    let Some(run) = all.get_mut(name) else { return };
    let Some((_, weapon)) = run.weapon.as_mut() else { return };
    for command in std::mem::take(&mut run.pending) {
        let outcome = match command {
            Command::Hand(kind) => weapon.start(kind, animator).map(|c| format!("started {c}")),
            Command::Reload => weapon.reload(animator).map(|c| format!("started {c}")),
            Command::Fire(n) => Ok(format!("{:?}", weapon.fire(n))),
            Command::Empty => {
                if weapon.state.mag.is_some() {
                    weapon.state.mag = Some(0);
                }
                weapon.state.trigger_reset = true;
                Ok(format!("{:?}", weapon.fire(1)))
            }
            Command::Selector(detent) => {
                let next = match detent.as_deref() {
                    Some(d) => weapon.mech.detent(d),
                    None => u8::try_from((usize::from(weapon.state.selector) + 1) % weapon.mech.detents.len().max(1)).ok(),
                };
                match next {
                    Some(i) => Ok(format!("{:?}", weapon.state.apply(&weapon.mech, Event::Selector(i), weapon.mech.tick_at(weapon.now)))),
                    None => Err("no such detent".into()),
                }
            }
            Command::Reset => {
                weapon.reset();
                Ok("reset".into())
            }
        };
        if let Err(e) = outcome {
            weapon.note(e);
        }
    }
    weapon.pre_tick(animator, dt);
}

/// After the animator's tick, with its model-space joint frames.
pub fn post_tick(name: &str, frames: &[(Quat, Vec3)]) {
    if let Some((_, weapon)) = runs().get_mut(name).and_then(|r| r.weapon.as_mut()) {
        weapon.post_tick(frames);
    }
}

/// A held weapon plays for `name`.
#[must_use]
pub fn driven(name: &str) -> bool {
    runs().get(name).is_some_and(|r| r.weapon.is_some())
}

/// After the viewer's last tick, with the final model-space joint frames:
/// keep each role bone's frame, the casings and the flash for the pose.
pub fn settle(name: &str, frames: &[(Quat, Vec3)]) {
    let mut all = runs();
    let Some(run) = all.get_mut(name) else { return };
    let Some((option, weapon)) = run.weapon.as_ref() else { return };
    run.parts = weapon.part_frames(frames);
    run.world = weapon.world(frames);
    let rest = run.extra.iter().find(|e| &e.option == option).map(|e| e.rest);
    run.casings.clear();
    run.flash = None;
    if let (Some(rest), Some(world)) = (rest, weapon.world(frames)) {
        let park = rigid_of(rest).apply(weapon.mech.park);
        run.casings = weapon.casing_frames(park);
        if weapon.flashing() {
            let m = weapon.muzzle();
            let p = weapon.mech.park;
            let to = Frame::new(Quat::IDENTITY, Vec3::new(genos_math::f32_from_f64(m[0] - p[0]), genos_math::f32_from_f64(m[1] - p[1]), genos_math::f32_from_f64(m[2] - p[2] + 0.004)));
            run.flash = Some(world.then(to).then(rest.inverse()));
        }
    }
}

/// Add the held weapon's joints to `pose` (whose dual quaternions are the
/// character's bones in document order): each role bone, casing and flash
/// joint of every weapon option. A role bone of the driven option takes
/// its part frame; the others, and parked casings, ride the holding bone.
/// `driven` is false for a clip that is not the animator.
pub fn extend_pose(name: &str, pose: &mut genos_scene::SnapshotPose, driven: bool) {
    let all = runs();
    let Some(run) = all.get(name) else { return };
    if run.extra.is_empty() || pose.bone_dual_quats.is_empty() {
        return;
    }
    let option = run.weapon.as_ref().filter(|_| driven).map(|(o, _)| o.as_str());
    for e in &run.extra {
        let hold = pose.bone_dual_quats.get(e.holder).copied().map_or(Frame::IDENTITY, frame_of_dq);
        let mine = option == Some(e.option.as_str());
        let moved = match &e.kind {
            ExtraKind::Role(bone) if mine => run.parts.iter().find(|(b, _)| b == bone).map(|(_, f)| f.then(e.rest.inverse())),
            ExtraKind::Casing(k, _) if mine => run.casings.iter().find(|(i, _)| i == k).map(|(_, f)| *f),
            ExtraKind::Flash(_) if mine => run.flash,
            _ => None,
        };
        let f = moved.unwrap_or(hold);
        pose.bone_dual_quats.push(dq_of_frame(f));
        if !pose.bones.is_empty() {
            let t = f.translation;
            pose.bones.push(genos_scene::SnapshotBone { name: extra_name(e), head: [t.x, t.y, t.z], tail: None, parent: None });
        }
    }
}

/// The snapshot bone name of a held weapon's joint.
#[must_use]
pub fn extra_name(e: &Extra) -> String {
    match &e.kind {
        ExtraKind::Role(bone) => format!("{}/{}:{bone}", e.slot, e.option),
        ExtraKind::Casing(k, _) => format!("{}/{}:casing_{k}", e.slot, e.option),
        ExtraKind::Flash(_) => format!("{}/{}:muzzle_flash", e.slot, e.option),
    }
}

/// Run one weapon command on the character `name`'s held weapon and reply
/// with its state: `{}` reads it; `{action: fire | empty | reload | rack |
/// release | selector | reset, count, detent}`; `{part: ROLE, value: V |
/// null}` holds a part (a slider) or lets it go; `{clear_parts: true}`.
/// A hand action starts on the next tick of the viewer's animator.
///
/// # Errors
/// `name` holds no weapon a mechanism drives (play the `animator` clip
/// first), or the action or part is unknown.
pub fn command(name: &str, args: &Value) -> Result<Value, String> {
    let mut all = runs();
    let run = all.get_mut(name).filter(|r| r.weapon.is_some()).ok_or_else(|| format!("{name} has no weapon mechanism (no assets/weapons/*.weapon names its key), and holds none (play the animator clip with a weapon worn)"))?;
    let mut outcome = None;
    if let Some(action) = args.get("action").and_then(Value::as_str) {
        let command = match action {
            "fire" => Some(Command::Fire(args.get("count").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(1))),
            "empty" => Some(Command::Empty),
            "reload" => Some(Command::Reload),
            "rack" => Some(Command::Hand(HandKind::Rack)),
            "release" | "bolt_catch" => Some(Command::Hand(HandKind::Release)),
            "mag_tactical" => Some(Command::Hand(HandKind::MagTactical)),
            "mag_empty" => Some(Command::Hand(HandKind::MagEmpty)),
            "selector" => Some(Command::Selector(args.get("detent").and_then(Value::as_str).map(str::to_owned))),
            "reset" => Some(Command::Reset),
            // Sliders let go at once: no tick needed.
            "clear_parts" => None,
            other => return Err(format!("{other} is not a held weapon action; the actions are fire, empty, reload, rack, release, mag_tactical, mag_empty, selector, reset, clear_parts")),
        };
        match command {
            Some(command) => {
                run.pending.push(command);
                outcome = Some(format!("queued {action}"));
            }
            None => {
                if let Some((_, w)) = run.weapon.as_mut() {
                    w.overrides.clear();
                }
            }
        }
    }
    let Some((_, weapon)) = run.weapon.as_mut() else { return Err("no held weapon".into()) };
    if let Some(part) = args.get("part").and_then(Value::as_str) {
        let role = Role::parse(part)?;
        let rig = weapon.mech.rig(role).ok_or_else(|| format!("{} has no {part}", weapon.mech.name))?;
        let travel = rig.travel;
        weapon.overrides.retain(|(r, _)| *r != role);
        if let Some(v) = args.get("value").and_then(Value::as_f64) {
            weapon.overrides.push((role, v.clamp(travel[0], travel[1])));
        }
    }
    if args.get("clear_parts").and_then(Value::as_bool) == Some(true) {
        weapon.overrides.clear();
    }
    let reply = weapon.state_json(outcome);
    Ok(with_world(reply, weapon, run.world))
}

/// The reply with where the weapon is (model space, after the last pose):
/// `origin` (its frame's origin) and `reach_target` (the action hand's
/// target, when it reaches): what a camera or a probe aims at.
fn with_world(reply: Value, weapon: &HeldWeapon, world: Option<Frame>) -> Value {
    let (Value::Object(mut pairs), Some(w)) = (reply.clone(), world) else { return reply };
    let point = |p: Vec3| array([p.x, p.y, p.z].into_iter().map(|c| float((f64::from(c) * 1e4).round() / 1e4)).collect());
    pairs.push(("origin".to_owned(), point(w.translation)));
    if let Some(t) = weapon.reaching.target {
        let f = genos_math::f32_from_f64;
        pairs.push(("reach_target".to_owned(), point(w.point(Vec3::new(f(t[0]), f(t[1]), f(t[2]))))));
    }
    Value::Object(pairs)
}

/// The held weapon's state for the viewer's reply, when `name` holds one.
#[must_use]
pub fn state(name: &str) -> Option<Value> {
    runs().get(name).and_then(|r| r.weapon.as_ref().map(|(_, w)| with_world(w.state_json(None), w, r.world)))
}

/// A clone of the held weapon of `name`, for probes and tests.
#[must_use]
pub fn snapshot(name: &str) -> Option<HeldWeapon> {
    runs().get(name).and_then(|r| r.weapon.as_ref()).map(|(_, w)| w.clone())
}
