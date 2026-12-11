//! Weapon rigs, mechanism data, and the weapon state model.
//!
//! A weapon document (`.weapon`, format `genos-weapon`) names the mesh
//! document it drives and, per standard role (`bolt_carrier`, `slide`,
//! `trigger`, ...), the bone, the parts bound to that bone, the motion axis
//! and the travel. [`state`] is the deterministic, replicable state model
//! (rounds, chamber, bolt, selector, the current action and its start tick).
//! [`motion`] turns a state and a time into a value per role and a rigid
//! transform per bone. [`casing`] is the cosmetic casing that a replicated
//! fire event spawns. [`gates`] checks a mechanism against its mesh.
//! [`hands`] times the hand actions (rack, release, magazine changes) by the
//! markers of one human clip per action type.
//!
//! The record is `docs/systems/weapons.md`.

pub mod casing;
pub mod doc;
pub mod finish;
pub mod gates;
pub mod hands;
pub mod mechanism;
pub mod motion;
pub mod net;
pub mod optic;
pub mod port;
pub mod state;

pub use mechanism::{Mechanism, Motion, Role, RoleRig};
pub use state::{Action, Bolt, Chamber, Event, HandAction, Outcome, WeaponState};
