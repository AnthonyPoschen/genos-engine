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
use genos_weapons::hands::{self, HandClip, HandKind, HandSet};
use genos_weapons::motion::{self, HandTiming, Rigid};
use genos_weapons::state::{Bolt, Chamber, Event, Outcome, WeaponState};
use genos_weapons::{Action, HandAction, Mechanism, Role};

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

/// The turn `a` after the turn `b`.
fn qmul(a: Quat, b: Quat) -> Quat {
    Frame::new(a, Vec3::ZERO).then(Frame::new(b, Vec3::ZERO)).rotation
}

/// Compose two rigid transforms: `a` after `b`.
fn then(a: Rigid, b: Rigid) -> Rigid {
    rigid_of(frame_of(a).then(frame_of(b)))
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
    /// The hand's turn the IK turns it to, in the weapon's frame (`[x, y, z, w]`).
    pub turn: Option<[f64; 4]>,
}

/// A magazine an empty change let fall from the hand.
#[derive(Clone, Copy, Debug)]
struct Dropped {
    /// The change's start tick: one drop per change.
    key: u32,
    /// The magazine's frame when the hand let it go (model space).
    from: Frame,
    /// Its fall, of the magazine bone's head.
    fall: Casing,
}

/// Seconds a dropped magazine lies on the ground before it goes.
pub const DROP_SECONDS: f64 = 4.0;
/// The height (m) of the dropped magazine's tracked point when it rests on the ground.
const DROP_REST: f64 = 0.02;
/// Seeds a live round's throw apart from the casings'.
const ROUND_SEED: u32 = 0x5EED_0001;

/// A held weapon with a mechanism, on one character.
///
/// Everything it draws comes from its [`WeaponState`] and the clock: the
/// hand action (its clip, the reach, the hand's turn), the parts, the
/// recoil, the casings, a live round a rack throws and a dropped magazine.
/// So a remote client that sets the replicated state each tick
/// ([`HeldWeapon::receive`]) draws the same arm and parts as the owner.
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
    /// The character's joint slots by name (the pouch's bone).
    pub slots: BTreeMap<String, usize>,
    sockets: Vec<WeaponSocket>,
    clips: BTreeMap<String, HandClip>,
    set: HandSet,
    /// The weapon tick the state was last stepped to.
    last_tick: u32,
    /// Local inputs for the next tick (a hand action starts on it).
    requests: Vec<Event>,
    /// Deferred events (a burst): weapon tick and event.
    queue: Vec<(u32, Event)>,
    /// The state comes from outside (a server): `pre_tick` does not step it.
    replica: bool,
    /// The hand action the animator was told to play: kind and start tick.
    shown: Option<(HandKind, u32)>,
    /// The magazine's frame in the hand's frame, keyed by the change's start
    /// tick: the old one from the grab, the new one from the pouch.
    carry_old: Option<(u32, Frame)>,
    carry_new: Option<(u32, Frame)>,
    dropped: Option<Dropped>,
    /// The magazine bone's head in the weapon's frame.
    mag_head: [f64; 3],
    /// Casings by shot count.
    pub casings: Vec<(u32, Casing)>,
    /// The live round the last rack threw out, by the rack's start tick.
    pub round: Option<(u32, Casing)>,
    fire_on: bool,
    /// Parts held at a value (the drawer's sliders).
    pub overrides: Vec<(Role, f64)>,
    pub reaching: Reaching,
    pub log: Vec<String>,
    /// The instance's finish (wear and dirt): two bytes a game sends with
    /// the instance when it spawns ([`genos_weapons::finish::Finish::encode`]);
    /// the `.weapon` `finish` at first, `None` to draw the maps as baked.
    pub finish: Option<genos_weapons::finish::Finish>,
}

fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn v3(p: [f64; 3]) -> Vec3 {
    let f = genos_math::f32_from_f64;
    Vec3::new(f(p[0]), f(p[1]), f(p[2]))
}

fn quat(q: [f64; 4]) -> Quat {
    let f = genos_math::f32_from_f64;
    Quat::new(f(q[0]), f(q[1]), f(q[2]), f(q[3]))
}

impl HeldWeapon {
    /// A loaded weapon held on animator slot `joint` at `local`, its sockets
    /// read from its mesh document `doc`, acting with the human clips `clips`.
    #[must_use]
    pub fn new(mech: Mechanism, doc: &Mesh, joint: usize, local: Frame, hand: Option<usize>, clips: BTreeMap<String, HandClip>) -> HeldWeapon {
        let sockets = doc.links.sockets.iter().map(|s| WeaponSocket { name: s.name.clone(), bone: s.bone.clone(), frame: socket_rigid(s) }).collect();
        let mag_head = mech.rig(Role::Magazine).and_then(|r| doc.model.bones.iter().find(|b| b.name == r.bone)).map_or(mech.park, |b| b.position);
        HeldWeapon {
            state: WeaponState::loaded(&mech),
            set: HandSet::resolve(&mech.hands, &clips),
            mech,
            now: 0.0,
            joint,
            local,
            hand,
            slots: BTreeMap::new(),
            sockets,
            clips,
            last_tick: 0,
            requests: Vec::new(),
            queue: Vec::new(),
            replica: false,
            shown: None,
            carry_old: None,
            carry_new: None,
            dropped: None,
            mag_head,
            casings: Vec::new(),
            round: None,
            fire_on: false,
            overrides: Vec::new(),
            reaching: Reaching::default(),
            log: Vec::new(),
            finish: None,
        }
        .finished()
    }

    /// The weapon with its mechanism's default finish.
    fn finished(mut self) -> HeldWeapon {
        self.finish = self.mech.finish;
        self
    }

    /// The character's joint slots by name: the pouch a magazine change
    /// draws from is on one of them.
    #[must_use]
    pub fn with_slots(mut self, slots: BTreeMap<String, usize>) -> HeldWeapon {
        self.slots = slots;
        self
    }

    fn secs(&self, tick: u32) -> f64 {
        f64::from(tick) / f64::from(self.mech.tick_hz)
    }

    /// The hand action playing (from the state), its clip and its clip time.
    fn playing(&self) -> Option<(HandAction, HandClip, f64)> {
        let h = self.state.hand?;
        let clip = self.set.get(h.kind)?.clone();
        Some((h, clip, self.now - self.secs(h.start)))
    }

    /// The hand action playing, and its clip time.
    #[must_use]
    pub fn action(&self) -> Option<(HandKind, &str, f64)> {
        let h = self.state.hand?;
        let clip = self.set.get(h.kind)?;
        Some((h.kind, clip.name.as_str(), self.now - self.secs(h.start)))
    }

    /// The rack's timing from the playing clip's markers.
    #[must_use]
    pub fn timing(&self) -> Option<HandTiming> {
        hands::timing_of(&self.state, &self.set)
    }

    /// The clip of each hand action kind this weapon plays.
    #[must_use]
    pub fn hand_set(&self) -> &HandSet {
        &self.set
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

    /// The grip socket's frame now for grip purpose `grip`, in the weapon's frame.
    #[must_use]
    pub fn grip_frame(&self, grip: &str) -> Option<Rigid> {
        let socket = self.mech.hands.socket(grip)?;
        self.socket_now(&self.values(), socket)
    }

    /// Start hand action `kind` on the next tick: the state takes it
    /// (`Event::Hand`) and the animator plays its clip from that tick.
    ///
    /// # Errors
    /// A hand action or a weapon action is playing, the weapon names no clip
    /// for the kind (or the clip sets do not have it), the clip lacks a
    /// marker, or the state refuses it (a release with the bolt forward).
    pub fn start(&mut self, kind: HandKind) -> Result<String, String> {
        if self.state.hand.is_some() || self.requests.iter().any(|e| matches!(e, Event::Hand(..))) {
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
        let clip = self.set.get(kind).ok_or_else(|| format!("no clip {name} with an action object in the character's clip sets"))?;
        hands::events(kind, clip, self.mech.capacity)?;
        self.requests.push(Event::Hand(kind, false));
        Ok(name)
    }

    /// Start the reload the state needs ([`hands::reload_plan`]); a rack
    /// after a change starts on the tick the change ends.
    ///
    /// # Errors
    /// As [`HeldWeapon::start`].
    pub fn reload(&mut self) -> Result<String, String> {
        let plan = hands::reload_plan(&self.state);
        let first = *plan.first().ok_or("nothing to reload")?;
        let name = self.start(first)?;
        if plan.get(1) == Some(&HandKind::Rack) {
            if let Some(Event::Hand(_, then_rack)) = self.requests.last_mut() {
                *then_rack = true;
            }
        }
        Ok(name)
    }

    /// Pull the trigger `count` times (a semi detent lets it go between).
    pub fn fire(&mut self, count: u32) -> Outcome {
        let tick = self.tick();
        let cycle = self.mech.ticks(self.mech.cycle.seconds) + 1;
        let auto = self.mech.detents.get(usize::from(self.state.selector)).is_some_and(|d| d.auto);
        let gap = if auto { self.mech.tick_at(60.0 / self.mech.cycle.rate_rpm.max(1.0)).max(cycle) } else { self.mech.tick_at(0.15).max(cycle + 1) };
        if self.state.hand.is_some() {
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

    /// The server's state for this tick (a remote client, or the owner's
    /// reconciled prediction): from now on `pre_tick` draws this state and
    /// does not step it.
    pub fn receive(&mut self, state: WeaponState) {
        self.state = state;
        self.replica = true;
    }

    /// Step one animator tick of `dt` seconds, before the animator's tick:
    /// the inputs and the hand action's events up to this tick (unless the
    /// state comes from a server), then what the animator draws from the
    /// state: the action clip, the hand's IK target and turn, the recoil.
    pub fn pre_tick(&mut self, animator: &mut Animator, dt: f64) {
        self.now += dt.max(0.0);
        let tick = self.tick();
        if !self.replica {
            let mut inputs = Vec::new();
            self.queue.retain(|(t, e)| {
                let due = *t <= tick;
                if due {
                    inputs.push((*t, *e));
                }
                !due
            });
            inputs.extend(std::mem::take(&mut self.requests).into_iter().map(|e| (tick, e)));
            for (_, event, out) in hands::run(&mut self.state, &self.mech, &self.set, self.last_tick, tick, &inputs) {
                self.note(format!("{event:?} -> {out:?}"));
            }
        }
        self.last_tick = tick;
        self.present(animator);
    }

    /// What the animator draws from the state now.
    fn present(&mut self, animator: &mut Animator) {
        let want = self.state.hand.map(|h| (h.kind, h.start));
        if want != self.shown {
            self.shown = want;
            if let Some(h) = self.state.hand {
                if let Some(name) = self.mech.hands.clip(h.kind).map(str::to_owned) {
                    // A state seen after its start plays the clip from where it is.
                    let back = genos_math::f32_from_f64(self.now - self.secs(h.start));
                    match animator.play_from(ACTION_LAYER, &name, back) {
                        Ok(()) => self.note(format!("hand {} ({name})", h.kind.name())),
                        Err(e) => self.note(format!("hand {}: {e}", h.kind.name())),
                    }
                }
            }
        }
        self.reaching = Reaching::default();
        if let Some((h, clip, t)) = self.playing() {
            // Each window's target; past its `off` the hand has let go, so its
            // target stays where the grip was then (the part springs on alone).
            let mut sum = [0.0; 3];
            let (mut total, mut best) = (0.0, (0.0, None));
            let mut turn: Option<(Quat, f32)> = None;
            let strip_end = clip.marker("pull").unwrap_or(0.0);
            for (r, w) in clip.reaches_at(t) {
                if r.grip == "magazine" && !h.had_mag && r.off <= strip_end {
                    continue;
                }
                let at = if t > r.off { self.secs(h.start) + r.off } else { self.now };
                let Some(socket) = self.mech.hands.socket(&r.grip) else { continue };
                let values = motion::role_values_timed(&self.mech, &self.state, at, &self.overrides, self.timing());
                let Some(frame) = self.socket_now(&values, socket) else { continue };
                let target = frame.apply(r.wrist);
                for k in 0..3 {
                    sum[k] += target[k] * w;
                }
                total += w;
                if w > best.0 {
                    best = (w, Some(r.grip.clone()));
                }
                if let Some(q) = r.hand {
                    // The socket's rest turn: a lever the hand presses (a turn role) does not turn the hand.
                    // A magazine the hand holds turns with it (an AK's rocks in about its front lug).
                    let rest = if r.grip == "magazine" { frame.rot } else { self.sockets.iter().find(|s| s.name == socket).map_or(frame.rot, |s| s.frame.rot) };
                    let q = qmul(quat(rest), quat(q));
                    let w = genos_math::f32_from_f64(w);
                    turn = Some(match turn {
                        None => (q, w),
                        Some((acc, sum_w)) => (acc.slerp(q, w / (sum_w + w)), sum_w + w),
                    });
                }
            }
            if total > 0.0 {
                let target = sum.map(|c| c / total);
                animator.set_socket(GRIP_TARGET, self.joint, self.local.point(v3(target)));
                let turn64 = turn.map(|(q, _)| [f64::from(q.x), f64::from(q.y), f64::from(q.z), f64::from(q.w)]);
                self.reaching = Reaching { grip: best.1, weight: total.min(1.0), hold: best.0, target: Some(target), turn: turn64 };
            }
            // The turn stays where the last window left it while the IK lets go (as the target does).
            if let Some((q, _)) = turn {
                animator.set_socket_turn(GRIP_TARGET, Some((self.joint, qmul(self.local.rotation, q).normalize(), 1.0)));
            }
        }
        let _ = animator.set(REACH, genos_math::f32_from_f64(self.reaching.weight));
        let firing = self.state.current.is_some_and(|c| c.action == Action::Fire && (0.0..FIRE_HOLD).contains(&(self.now - self.secs(c.start))));
        if firing != self.fire_on {
            let _ = animator.set(FIRE_PARAM, if firing { 1.0 } else { 0.0 });
            self.fire_on = firing;
        }
    }

    /// The weapon's frame in model space, from the joints' model-space frames.
    #[must_use]
    pub fn world(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        let (rotation, translation) = frames.get(self.joint).copied()?;
        Some(Frame { rotation, translation }.then(self.local))
    }

    fn hand_frame(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        self.hand.and_then(|h| frames.get(h).copied()).map(|(rotation, translation)| Frame { rotation, translation })
    }

    /// The pouch a magazine out of the weapon and out of the hand sits in
    /// (model space): the playing clip's, else the tactical change's.
    #[must_use]
    pub fn pouch(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        let stow = self.playing().and_then(|(_, c, _)| c.stow).or_else(|| self.set.get(HandKind::MagTactical).and_then(|c| c.stow.clone()))?;
        let (q, t) = frames.get(*self.slots.get(&stow.bone)?).copied()?;
        Some(Frame { rotation: q, translation: t }.then(Frame::new(quat(stow.rot), v3(stow.trans))))
    }

    /// After the animator's tick, with its model-space joint frames: the
    /// magazines go into the hand (the old one at the grab, the new one at
    /// the pouch) and an empty change lets the old one fall; a shot's casing
    /// and a live round a rack clears leave the port.
    pub fn post_tick(&mut self, frames: &[(Quat, Vec3)]) {
        let Some(world) = self.world(frames) else { return };
        let values = self.values();
        let hand = self.hand_frame(frames);
        let seated = self.mech.rig(Role::Magazine).map(|rig| world.then(frame_of(self.role_rigid(&values, &rig.bone))));
        if let Some((h, clip, t)) = self.playing() {
            if h.had_mag && clip.carries(t) && self.carry_old.map(|c| c.0) != Some(h.start) {
                if let (Some(hand), Some(mag)) = (hand, seated) {
                    self.carry_old = Some((h.start, hand.inverse().then(mag)));
                }
            }
            let draws = !h.had_mag || h.kind == HandKind::MagEmpty;
            if let (Some(at), true) = (clip.marker("stow"), draws) {
                if t >= at && clip.carries(t) && self.carry_new.map(|c| c.0) != Some(h.start) {
                    if let (Some(hand), Some(pouch)) = (hand, self.pouch(frames)) {
                        self.carry_new = Some((h.start, hand.inverse().then(pouch)));
                    }
                }
            }
            if let (HandKind::MagEmpty, true, Some(at), Some(hand)) = (h.kind, h.had_mag, clip.marker("drop"), hand) {
                if let Some((_, carry)) = self.carry_old.filter(|c| c.0 == h.start && t >= at && self.dropped.map(|d| d.key) != Some(h.start)) {
                    let from = hand.then(carry);
                    let p = from.point(v3(self.mag_head));
                    let side = rigid_of(world).turn([0.25, 0.0, 0.1]);
                    let axis = rigid_of(world).turn([0.0, 0.0, 1.0]);
                    let fall = Casing { spawn: self.now, pos: [f64::from(p.x), f64::from(p.y), f64::from(p.z)], vel: [side[0], -0.3, side[2]], spin: 3.0, axis, lifetime: DROP_SECONDS, restitution: 0.2 };
                    self.dropped = Some(Dropped { key: h.start, from, fall });
                }
            }
        }
        let port_name = self.mech.ejection.socket.clone();
        let port = self.socket_now(&values, &port_name).map_or(self.mech.park, |r| r.trans);
        let w = rigid_of(world);
        let place = |c: Casing| Casing { pos: w.apply(c.pos), vel: w.turn(c.vel), axis: w.turn(c.axis), ..c };
        if let Some(c) = self.state.current.filter(|c| c.action == Action::Fire) {
            let shot = self.state.shots;
            let spawn = self.secs(c.start) + self.mech.cycle.seconds * self.mech.cycle.eject_at;
            if !self.casings.iter().any(|(s, k)| *s == shot && (k.spawn - spawn).abs() < 1e-9) {
                self.casings.retain(|(s, _)| *s != shot);
                self.casings.push((shot, place(casing::spawn(&self.mech, port, shot, spawn))));
                if self.casings.len() > CASINGS {
                    self.casings.remove(0);
                }
            }
        }
        // A shot the server refused takes its casing back.
        let shots = self.state.shots;
        self.casings.retain(|(s, _)| *s <= shots);
        if let Some(c) = self.state.current.filter(|c| c.action == Action::Rack && c.ejected == Chamber::Loaded) {
            if self.round.map(|r| r.0) != Some(c.start) {
                let pull = self.timing().map_or(self.mech.durations.rack * 0.4, |t| t.pull);
                self.round = Some((c.start, place(casing::spawn(&self.mech, port, c.start ^ ROUND_SEED, self.secs(c.start) + pull))));
            }
        }
    }

    /// The main magazine's frame (the one the weapon holds, the hand takes
    /// out and an empty change drops) and the spare's (the one the hand
    /// draws from the pouch), in model space. Where both are in the same
    /// place they are one magazine to the eye.
    fn magazines(&self, frames: &[(Quat, Vec3)], world: Frame, values: &[(Role, f64)]) -> Option<(Frame, Frame)> {
        let rig = self.mech.rig(Role::Magazine)?;
        let seated = world.then(frame_of(self.role_rigid(values, &rig.bone)));
        let hand = self.hand_frame(frames);
        let held = self.playing().and_then(|(h, clip, t)| {
            let (_, to) = clip.carry?;
            if !clip.carries(t) {
                return None;
            }
            let new = self.carry_new.filter(|c| c.0 == h.start && clip.marker("stow").is_some_and(|at| t >= at)).map(|(k, f)| (k, self.toward_grip(&clip, t, f)));
            let dropped = h.kind == HandKind::MagEmpty && clip.marker("drop").is_some_and(|at| t >= at);
            let old = self.carry_old.filter(|c| c.0 == h.start && !dropped);
            let f = hand?.then(new.or(old)?.1);
            let x = genos_math::f32_from_f64(smoothstep((t - (to - CARRY_BLEND)) / CARRY_BLEND));
            Some(Frame::new(f.rotation.slerp(seated.rotation, x), f.translation + (seated.translation - f.translation) * x))
        });
        let falling = self.dropped.and_then(|d| {
            let at = casing::at(&d.fall, DROP_REST, self.now)?;
            let p0 = v3(d.fall.pos);
            let turn = Quat::from_axis_angle(v3(d.fall.axis), genos_math::f32_from_f64(at.angle));
            Some(Frame::new(Quat::IDENTITY, v3(at.pos)).then(Frame::new(turn, Vec3::ZERO)).then(Frame::new(Quat::IDENTITY, Vec3::ZERO - p0)).then(d.from))
        });
        let rest = if self.state.mag.is_none() { self.pouch(frames).unwrap_or(seated) } else { seated };
        Some((falling.or(held).unwrap_or(rest), held.unwrap_or(rest)))
    }

    /// The new magazine's frame in the hand: as the hand took it from the
    /// pouch (`at_pouch`), eased from the pouch to the magazine window that
    /// seats it onto the frame the hand holds the magazine grip by (its
    /// socket, the window's wrist and the hand's turn). So the hand and the
    /// magazine meet the well as one, on a magazine that slides in and on
    /// one that rocks in.
    fn toward_grip(&self, clip: &HandClip, t: f64, at_pouch: Frame) -> Frame {
        let Some(stow) = clip.marker("stow") else { return at_pouch };
        let Some(r) = clip.reach.iter().find(|r| r.grip == "magazine" && r.start >= stow) else { return at_pouch };
        let (Some(q), Some(socket)) = (r.hand, self.mech.hands.socket("magazine").and_then(|n| self.sockets.iter().find(|s| s.name == n))) else { return at_pouch };
        // The hand's frame in the magazine bone's: the socket, then the wrist and the turn in it.
        let grip = frame_of(socket.frame).then(Frame::new(quat(q), v3(r.wrist))).inverse();
        let x = genos_math::f32_from_f64(smoothstep((t - stow) / (r.on - stow).max(1e-6)));
        Frame::new(at_pouch.rotation.slerp(grip.rotation, x), at_pouch.translation + (grip.translation - at_pouch.translation) * x)
    }

    /// Each role bone's frame in model space (the weapon's frame, moved by
    /// the role), from the joints' model-space frames. The magazine rides
    /// the hand while the hand carries it (over the carry's last
    /// [`CARRY_BLEND`] seconds it eases onto its place in the weapon), sits
    /// in the pouch while it is out, and falls when an empty change drops it.
    #[must_use]
    pub fn part_frames(&self, frames: &[(Quat, Vec3)]) -> Vec<(String, Frame)> {
        let Some(world) = self.world(frames) else { return Vec::new() };
        let values = self.values();
        let mags = self.magazines(frames, world, &values);
        self.mech
            .roles
            .iter()
            .map(|rig| match (rig.role, mags) {
                (Role::Magazine, Some((main, _))) => (rig.bone.clone(), main),
                _ => (rig.bone.clone(), world.then(frame_of(self.role_rigid(&values, &rig.bone)))),
            })
            .collect()
    }

    /// The spare magazine's frame in model space: with the main one but when
    /// the hand draws it from the pouch while the main one falls.
    #[must_use]
    pub fn spare_frame(&self, frames: &[(Quat, Vec3)]) -> Option<Frame> {
        let world = self.world(frames)?;
        self.magazines(frames, world, &self.values()).map(|(_, spare)| spare)
    }

    /// The magazine bone's head in the weapon's frame (a point on the magazine).
    #[must_use]
    pub fn mag_point(&self) -> [f64; 3] {
        self.mag_head
    }

    /// The dropped magazine falls or lies on the ground now.
    #[must_use]
    pub fn dropping(&self) -> bool {
        self.dropped.is_some_and(|d| casing::at(&d.fall, DROP_REST, self.now).is_some())
    }

    /// The live casings now: index and the transform that moves a casing
    /// built at `park` (model space) to where it is.
    #[must_use]
    pub fn casing_frames(&self, park: [f64; 3]) -> Vec<(usize, Frame)> {
        self.casings.iter().enumerate().filter_map(|(k, (_, c))| casing::at(c, 0.0, self.now).map(|at| (k, frame_of(casing::transform(c, &at, park))))).collect()
    }

    /// The live round in the air or on the ground: the transform that moves
    /// a round built at `park` (model space) to where it is.
    #[must_use]
    pub fn round_frame(&self, park: [f64; 3]) -> Option<Frame> {
        let (_, c) = self.round?;
        casing::at(&c, 0.0, self.now).map(|at| frame_of(casing::transform(&c, &at, park)))
    }

    /// The muzzle flash shows now.
    #[must_use]
    pub fn flashing(&self) -> bool {
        self.state.current.is_some_and(|c| c.action == Action::Fire && (0.0..FLASH_SECONDS).contains(&(self.now - self.secs(c.start))))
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
        self.requests.clear();
        self.queue.clear();
        self.carry_old = None;
        self.carry_new = None;
        self.dropped = None;
        self.casings.clear();
        self.round = None;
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
            ("casings", int(i64::try_from(self.casings.iter().filter(|(_, c)| casing::at(c, 0.0, self.now).is_some()).count()).unwrap_or(0))),
            ("round", flag(self.round.is_some_and(|(_, c)| casing::at(&c, 0.0, self.now).is_some()))),
            ("dropped_mag", flag(self.dropping())),
            ("replicated", string(genos_weapons::net::encode(s).iter().fold(String::new(), |mut hex, b| {
                use std::fmt::Write as _;
                let _ = write!(hex, "{b:02x}");
                hex
            }))),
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
    /// The live round a rack clears, built at the park point.
    Round([f64; 3]),
    /// The spare magazine (the role bone it copies): the one the hand draws
    /// from the pouch while an empty change drops the old one.
    Spare(String),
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
    round: Option<Frame>,
    spare: Option<Frame>,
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
const COPPER: [f32; 3] = [0.72, 0.36, 0.2];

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
    // The live round: the case and a bullet ahead of it along the bore.
    let round = Extra { slot: slot.to_owned(), option: option.to_owned(), kind: ExtraKind::Round(park), holder: usize::from(holder), rest: place };
    let joint = add(snapshot, round, v3(park));
    let ring: Vec<[f64; 2]> = (0..8).map(|i| (std::f64::consts::TAU * f64::from(i) / 8.0).sin_cos()).map(|(s, c)| [c * radius, s * radius]).collect();
    let mut verts = Vec::new();
    for z in [-len * 0.5, len * 0.5] {
        verts.extend(ring.iter().map(|r| place.point(v3([park[0] + r[0], park[1] + r[1], park[2] + z]))));
    }
    let mut shape: Vec<Vec<usize>> = (0..8).map(|i| vec![i, (i + 1) % 8, 8 + (i + 1) % 8, 8 + i]).collect();
    shape.push((0..8).rev().collect());
    append_shape(snapshot, joint, &verts, &shape, BRASS, set, faces);
    let mut tip: Vec<Vec3> = ring.iter().map(|r| place.point(v3([park[0] + r[0] * 0.8, park[1] + r[1] * 0.8, park[2] + len * 0.5]))).collect();
    tip.push(place.point(v3([park[0], park[1], park[2] + len * 0.5 + len * 0.55])));
    let shape: Vec<Vec<usize>> = (0..8).map(|i| vec![i, (i + 1) % 8, 8]).collect();
    append_shape(snapshot, joint, &tip, &shape, COPPER, set, faces);
    joints
}

/// Add the spare magazine's joint (a copy of role bone `bone`, at its rest
/// head) for a held weapon; the caller appends the magazine's faces on it.
#[must_use]
#[expect(clippy::too_many_arguments, reason = "the snapshot, the weapon and where it sits, as dress_weapon; one call site")]
pub fn add_spare(snapshot: &mut genos_scene::MeshSnapshot, doc: &Mesh, bone: &str, slot: &str, option: &str, holder: u16, place: Frame, extra: &mut Vec<Extra>) -> u16 {
    let at = doc.model.bones.iter().find(|b| b.name == bone).map_or([0.0; 3], |b| b.position);
    let f = genos_math::f32_from_f64;
    let head = place.point(Vec3::new(f(at[0]), f(at[1]), f(at[2])));
    let joint = Extra { slot: slot.to_owned(), option: option.to_owned(), kind: ExtraKind::Spare(bone.to_owned()), holder: usize::from(holder), rest: place };
    snapshot.bones.push(genos_scene::SnapshotBone { name: extra_name(&joint), head: [head.x, head.y, head.z], tail: None, parent: None });
    extra.push(joint);
    u16::try_from(snapshot.bones.len() - 1).unwrap_or(u16::MAX)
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
    let root = crate::mesh_snapshot::document_root(name);
    let found = crate::held::held_meshes(mesh, &root).0.into_iter().find(|h| h.slot == crate::held::HOLD_SOCKET && crate::held::worn(name, mesh, &h.slot).as_deref() == Some(h.option.as_str()));
    let made = found.and_then(|held| {
        let key = held.mesh.links.key.as_ref()?.as_str().to_owned();
        let mechanism = mechanism_for(&root, &key)?;
        let joint = *rig.slot.get(&held.bone)?;
        let clips = crate::rig_bridge::clip_actions(mesh, &root, worn);
        Some((held.option.clone(), HeldWeapon::new(mechanism, &held.mesh, joint, held.attachment.local, rig.slot.get(ACTION_HAND).copied(), clips).with_slots(rig.slot.clone())))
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
            Command::Hand(kind) => weapon.start(kind).map(|c| format!("started {c}")),
            Command::Reload => weapon.reload().map(|c| format!("started {c}")),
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
    run.spare = weapon.spare_frame(frames);
    run.world = weapon.world(frames);
    let rest = run.extra.iter().find(|e| &e.option == option).map(|e| e.rest);
    run.casings.clear();
    run.flash = None;
    run.round = None;
    if let (Some(rest), Some(world)) = (rest, weapon.world(frames)) {
        let park = rigid_of(rest).apply(weapon.mech.park);
        run.casings = weapon.casing_frames(park);
        run.round = weapon.round_frame(park);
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
            ExtraKind::Round(_) if mine => run.round,
            ExtraKind::Spare(_) if mine => run.spare.map(|f| f.then(e.rest.inverse())),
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
        ExtraKind::Round(_) => format!("{}/{}:live_round", e.slot, e.option),
        ExtraKind::Spare(bone) => format!("{}/{}:{bone}_spare", e.slot, e.option),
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
    let default = all.get(name).and_then(|r| r.weapon.as_ref()).and_then(|(_, w)| w.mech.finish);
    if crate::weapon_finish::command(name, args, default)? {
        if let Some((_, w)) = all.get_mut(name).and_then(|r| r.weapon.as_mut()) {
            w.finish = crate::weapon_finish::get(name).or(default);
        }
        if args.get("action").is_none() && args.get("part").is_none() && all.get(name).is_none_or(|r| r.weapon.is_none()) {
            // A character not yet playing: the finish is drawn all the same.
            return Ok(genos_mcp::json::object([("finish", crate::weapon_finish::json(name, default))]));
        }
    }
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
    Ok(with_finish(with_world(reply, weapon, run.world), name, weapon.mech.finish))
}

/// The reply with the weapon's `finish` ([`crate::weapon_finish::json`]).
fn with_finish(reply: Value, name: &str, default: Option<genos_weapons::finish::Finish>) -> Value {
    let Value::Object(mut pairs) = reply else { return reply };
    pairs.push(("finish".to_owned(), crate::weapon_finish::json(name, default)));
    Value::Object(pairs)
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
    runs().get(name).and_then(|r| r.weapon.as_ref().map(|(_, w)| with_finish(with_world(w.state_json(None), w, r.world), name, w.mech.finish)))
}

/// A clone of the held weapon of `name`, for probes and tests.
#[must_use]
pub fn snapshot(name: &str) -> Option<HeldWeapon> {
    runs().get(name).and_then(|r| r.weapon.as_ref()).map(|(_, w)| w.clone())
}
