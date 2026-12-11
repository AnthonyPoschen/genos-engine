//! The weapon state model: integers and enums only, stepped by events at
//! ticks, so a server and every client reach the same state from the same
//! events.

use crate::hands::HandKind;
use crate::mechanism::Mechanism;

/// What is in the chamber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chamber {
    Empty,
    Loaded,
    Spent,
}

/// Where the bolt (or the slide) rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bolt {
    Forward,
    /// Held open by the bolt catch or slide stop.
    LockedBack,
}

/// An action the mechanism plays from its start tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// A shot: the cycled part runs back and forward (or to the lock).
    Fire,
    /// The trigger is pulled on an empty chamber: the hammer falls, nothing else.
    DryFire,
    /// A hand pulls the charging handle or the slide fully back and lets go.
    Rack,
    MagOut,
    MagIn,
    /// The bolt catch or slide release is pressed: the held-open part runs forward.
    BoltCatchRelease,
}

impl Action {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Action::Fire => "fire",
            Action::DryFire => "dry_fire",
            Action::Rack => "rack",
            Action::MagOut => "mag_out",
            Action::MagIn => "mag_in",
            Action::BoltCatchRelease => "bolt_catch_release",
        }
    }

    /// Seconds the action takes on this weapon.
    #[must_use]
    pub fn seconds(self, mech: &Mechanism) -> f64 {
        match self {
            Action::Fire => mech.cycle.seconds,
            Action::DryFire => 0.03,
            Action::Rack => mech.durations.rack,
            Action::MagOut => mech.durations.mag_out,
            Action::MagIn => mech.durations.mag_in,
            Action::BoltCatchRelease => mech.durations.release,
        }
    }
}

/// The action playing, with what the motion needs to draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Current {
    pub action: Action,
    pub start: u32,
    /// The cycled part was held open when the action began.
    pub from_locked: bool,
    /// The cycled part ends held open.
    pub to_locked: bool,
    /// What a rack threw out of the chamber (`Empty` for nothing).
    pub ejected: Chamber,
}

/// The hand action playing: what a remote client needs to draw the arm.
/// Everything else (the clip time, the reach, the events at the markers)
/// comes from the clip set and the tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HandAction {
    pub kind: HandKind,
    /// The weapon tick of the clip's time 0.
    pub start: u32,
    /// A magazine was in when it started (a change with none strips nothing).
    pub had_mag: bool,
    /// A reload plan: a rack starts on the tick this action ends.
    pub then_rack: bool,
}

/// An input to the state model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// One trigger pull (one round on an auto detent while held).
    Fire,
    /// The finger lets the trigger go forward: a semi detent may fire again.
    TriggerRelease,
    MagOut,
    /// A magazine with this many rounds goes in.
    MagIn(u16),
    Rack,
    BoltCatchRelease,
    /// Turn the selector to the detent at this index.
    Selector(u8),
    /// A hand action starts (`then_rack`: a rack follows it). Its own
    /// events come at its clip's markers ([`crate::hands::advance`]).
    Hand(HandKind, bool),
}

/// Why an event did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// Another action is still playing.
    Busy,
    /// The selector is on a safe detent.
    Safe,
    /// A semi detent needs the trigger let go first.
    TriggerNotReset,
    /// The bolt is held open: release it or rack first.
    BoltOpen,
    /// The bolt is already forward.
    BoltForward,
    NoMagazine,
    MagazineIn,
    TooManyRounds,
    NoDetent,
}

impl Refusal {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Refusal::Busy => "busy",
            Refusal::Safe => "safe",
            Refusal::TriggerNotReset => "trigger_not_reset",
            Refusal::BoltOpen => "bolt_open",
            Refusal::BoltForward => "bolt_forward",
            Refusal::NoMagazine => "no_magazine",
            Refusal::MagazineIn => "magazine_in",
            Refusal::TooManyRounds => "too_many_rounds",
            Refusal::NoDetent => "no_detent",
        }
    }
}

/// What an event did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    Started(Action),
    /// Changed the state without an action (trigger release, selector).
    Set,
    Refused(Refusal),
}

/// The replicated weapon state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WeaponState {
    /// Rounds in the inserted magazine; `None` when no magazine is in.
    pub mag: Option<u16>,
    pub chamber: Chamber,
    pub bolt: Bolt,
    /// Index into the mechanism's detents.
    pub selector: u8,
    /// The ejection port cover opens on the first bolt movement and stays open.
    pub port_open: bool,
    pub trigger_reset: bool,
    pub current: Option<Current>,
    /// Shots fired; seeds each casing.
    pub shots: u32,
    /// The hand action playing.
    pub hand: Option<HandAction>,
}

impl WeaponState {
    /// A loaded weapon: a full magazine, a round chambered (the magazine one
    /// short), bolt forward, on the first detent that is not safe.
    #[must_use]
    pub fn loaded(mech: &Mechanism) -> Self {
        let selector = mech.detents.iter().position(|d| !d.safe).and_then(|i| u8::try_from(i).ok()).unwrap_or(0);
        WeaponState {
            mag: Some(mech.capacity.saturating_sub(1)),
            chamber: Chamber::Loaded,
            bolt: Bolt::Forward,
            selector,
            port_open: false,
            trigger_reset: true,
            current: None,
            shots: 0,
            hand: None,
        }
    }

    /// An action is still playing at `tick`.
    #[must_use]
    pub fn busy(&self, mech: &Mechanism, tick: u32) -> bool {
        self.current.is_some_and(|c| tick < c.start.saturating_add(mech.ticks(c.action.seconds(mech))))
    }

    /// The selector is on a safe detent.
    #[must_use]
    pub fn safe(&self, mech: &Mechanism) -> bool {
        mech.detents.get(usize::from(self.selector)).is_none_or(|d| d.safe)
    }

    /// A trigger pull now would fire a round.
    #[must_use]
    pub fn ready(&self, mech: &Mechanism) -> bool {
        self.chamber == Chamber::Loaded && self.bolt == Bolt::Forward && !self.safe(mech)
    }

    /// Rounds in the weapon: the magazine and the chamber.
    #[must_use]
    pub fn rounds(&self) -> u16 {
        self.mag.unwrap_or(0) + u16::from(self.chamber == Chamber::Loaded)
    }

    /// The bolt runs forward from the rear: it strips a round when the
    /// magazine has one, is held open on an empty magazine when it came from
    /// a stroke that the follower can catch (`catchable`), else it closes on
    /// an empty chamber.
    fn feed(&mut self, catchable: bool) {
        match self.mag {
            Some(n) if n > 0 => {
                self.mag = Some(n - 1);
                self.chamber = Chamber::Loaded;
                self.bolt = Bolt::Forward;
            }
            Some(_) if catchable => {
                self.chamber = Chamber::Empty;
                self.bolt = Bolt::LockedBack;
            }
            _ => {
                self.chamber = Chamber::Empty;
                self.bolt = Bolt::Forward;
            }
        }
    }

    fn start(&mut self, action: Action, tick: u32, from_locked: bool, ejected: Chamber) -> Outcome {
        self.current = Some(Current { action, start: tick, from_locked, to_locked: self.bolt == Bolt::LockedBack, ejected });
        Outcome::Started(action)
    }

    /// Apply `event` at `tick`.
    pub fn apply(&mut self, mech: &Mechanism, event: Event, tick: u32) -> Outcome {
        let busy = self.busy(mech, tick);
        let from_locked = self.bolt == Bolt::LockedBack;
        match event {
            Event::Selector(index) => {
                if usize::from(index) >= mech.detents.len() {
                    return Outcome::Refused(Refusal::NoDetent);
                }
                self.selector = index;
                Outcome::Set
            }
            Event::TriggerRelease => {
                self.trigger_reset = true;
                Outcome::Set
            }
            _ if busy => Outcome::Refused(Refusal::Busy),
            Event::Hand(..) | Event::Fire if self.hand.is_some() => Outcome::Refused(Refusal::Busy),
            Event::Hand(kind, then_rack) => {
                if matches!(kind, HandKind::Release | HandKind::MagEmpty) && self.bolt != Bolt::LockedBack {
                    return Outcome::Refused(Refusal::BoltForward);
                }
                self.hand = Some(HandAction { kind, start: tick, had_mag: self.mag.is_some(), then_rack });
                Outcome::Set
            }
            Event::Fire => {
                let detent = mech.detents.get(usize::from(self.selector));
                if detent.is_none_or(|d| d.safe) {
                    return Outcome::Refused(Refusal::Safe);
                }
                let auto = detent.is_some_and(|d| d.auto);
                if !auto && !self.trigger_reset {
                    return Outcome::Refused(Refusal::TriggerNotReset);
                }
                if self.bolt == Bolt::LockedBack {
                    return Outcome::Refused(Refusal::BoltOpen);
                }
                self.trigger_reset = false;
                if self.chamber != Chamber::Loaded {
                    return self.start(Action::DryFire, tick, false, Chamber::Empty);
                }
                self.shots = self.shots.wrapping_add(1);
                self.port_open = true;
                self.chamber = Chamber::Spent;
                self.feed(mech.hold_open);
                self.start(Action::Fire, tick, false, Chamber::Spent)
            }
            Event::MagOut => {
                if self.mag.is_none() {
                    return Outcome::Refused(Refusal::NoMagazine);
                }
                self.mag = None;
                self.start(Action::MagOut, tick, from_locked, Chamber::Empty)
            }
            Event::MagIn(rounds) => {
                if self.mag.is_some() {
                    return Outcome::Refused(Refusal::MagazineIn);
                }
                if rounds > mech.capacity {
                    return Outcome::Refused(Refusal::TooManyRounds);
                }
                self.mag = Some(rounds);
                self.start(Action::MagIn, tick, from_locked, Chamber::Empty)
            }
            Event::Rack => {
                let ejected = self.chamber;
                self.port_open = true;
                self.chamber = Chamber::Empty;
                self.feed(mech.hold_open);
                self.start(Action::Rack, tick, from_locked, ejected)
            }
            Event::BoltCatchRelease => {
                if self.bolt != Bolt::LockedBack {
                    return Outcome::Refused(Refusal::BoltForward);
                }
                self.feed(false);
                self.start(Action::BoltCatchRelease, tick, true, Chamber::Empty)
            }
        }
    }

    /// The reload the weapon needs now: `tactical` with a round chambered
    /// (a magazine change is enough), `empty` when the bolt is held open
    /// (a magazine, then the bolt catch or a rack), else `none` when ready.
    #[must_use]
    pub fn reload_kind(&self) -> &'static str {
        match (self.chamber, self.bolt) {
            (_, Bolt::LockedBack) => "empty",
            (Chamber::Loaded, Bolt::Forward) if self.mag.is_some_and(|n| n > 0) => "none",
            (Chamber::Loaded, Bolt::Forward) => "tactical",
            (Chamber::Empty | Chamber::Spent, Bolt::Forward) => "rack",
        }
    }
}
