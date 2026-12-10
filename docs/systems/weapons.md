# Weapons

The weapons system owns the weapon rigs, the mechanism data (`.weapon`), the weapon state model, the firing cycle, and the cosmetic casings. The crate is `crates/weapons` (`genos-weapons`). The debug binary is `debug/weapons` (`genos-weapons`).

## Goal

A game can fire, reload and rack a weapon from replicated state. Every client draws the same mechanism, the same casing and the same muzzle event from that state. An agent can see and edit each moving part and each rule.

## Intent

- **Rig.** Each weapon mesh document has a bone per moving part, under the `weapon` bone. The bone names are the standard roles, not names per weapon: `bolt_carrier`, `charging_handle`, `slide`, `barrel`, `trigger`, `hammer`, `magazine`, `mag_release`, `bolt_catch`, `selector`, `ejection_port_cover`. A weapon that has no such part leaves the role out. The parts of a role are bound rigidly to its bone (`lock_part_bone`). The bone's head is the role's pivot; its tail points along the motion axis. `assets/source/m4/build/rig.py` writes the rig from the mechanism file.
- **Mechanism data.** A `.weapon` document (format `genos-weapon`, asset kind `weapon`) refers to its mesh document by path and key. Per role it gives the parts, the motion (`slide` in metres or `turn` in degrees about `axis` through `pivot`), the travel `[least, most]`, the rest value, an optional leader (`follows` with a piecewise map), and the parts it must never cross (`clear_of`). It also gives the capacity, the cycled role (`cycles`) and the pulled role (`pulls`), the hold-open value (`lock_value`), the selector detents (name, value, `safe`, `auto`), the cycle shares, the hand-action times, the ejection (socket, direction, cone, speed, spin, restitution, lifetime, case size), the sockets by purpose, the supported actions, the firer's face reference, and a park point for the viewer. A separate document keeps the mesh document's format unchanged, and the asset index checks its mesh reference.
- **State model.** `WeaponState` holds integers and enums only: rounds in the magazine (or no magazine), the chamber (empty, loaded, spent), the bolt (forward, locked back), the selector detent, the port cover, the trigger reset, the current action with its start tick, and the shot count. `apply(event, tick)` is the only step. Events: `Fire`, `TriggerRelease`, `MagOut`, `MagIn(rounds)`, `Rack`, `BoltCatchRelease`, `Selector(i)`.
- **Rules.** A shot strips the next round. The shot that empties a magazine locks the bolt open; with no magazine the bolt closes on an empty chamber. A magazine change with a round chambered is a tactical reload: the weapon is ready. With the bolt locked back, a new magazine leaves the bolt open: the trigger is refused until the bolt catch or a rack. A rack ejects what is in the chamber and feeds. A safe detent blocks the trigger. A semi detent needs the trigger released between shots; an auto detent fires on each pull while it is held. An event during an action (except the selector and the trigger release) is refused as busy.
- **Motion.** `motion::role_values(state, time)` gives each role's value from the state and the time since the action's start, so no timeline is replicated. A shot runs the cycled part out (ease out) to `back`, holds to `dwell`, and returns under the spring (ease in) to rest or to the lock. The charging handle stays forward while the weapon fires; on a rack the carrier follows the handle (`follows`). The pistol barrel tilts after the slide unlocks (3 mm), up to 2.5 degrees at 8 mm. The trigger is pulled through the shot; the hammer falls and the carrier cocks it again. A slider value (`overrides`) holds one part; its followers still follow.
- **Casings and muzzle.** A fire event spawns a casing at the ejection-port socket at `eject_at` of the cycle. Its direction, speed and tumble come from a SplitMix64 stream seeded by the shot count, so each client throws the same casing without a message. It falls under gravity, bounces on a ground plane, and fades over the last quarter of its life. The muzzle event is the muzzle socket at the shot's tick; the viewer shows a flash marker there for 30 ms. There is no flash effect in the renderer yet.

## Game use

- The mesh viewer's Weapon drawer (and `editor_viewer` `viewer_view` `weapon`) plays a weapon document alone: state, actions, a slider per part. See `skills/hard-surface-weapons/SKILL.md`.
- A character holds the weapon by its sockets (`grip_r`, `foregrip_l`). The grab sockets (`charging_handle_grab`, `slide_grab`, `bolt_catch_button`, `mag_release_button`) ride on their role bones, so a hand IK target follows the part. The action layer that drives the hands (phase 3) is not built.

## Networking

- Replicated state: rounds in the magazine (or none), chamber, bolt, selector, port cover, trigger reset, current action and its start tick, shot count: 17 bytes (`net::encode`).
- Authority: the server.
- Prediction / rollback: the client predicts its own fire and hand actions at once (`net::Predictor::input`) and reconciles on each server state (`reconcile`: the server's state, then the inputs after its tick again).
- Determinism: integer state and integer ticks; the motion and the casing are functions of the state, the tick rate and the shot count. `net::hash` is FNV-1a over the encoded state.
- Headless server: the state model and the gates run with no renderer and no mesh (`genos-weapons --gates` reads the mesh only for the geometry gates). Casings and the flash are cosmetic and local.

## Probes (failure modes and tunables)

| Failure mode | Probe |
|---|---|
| A part runs past its travel (a follower map, a cycle share) | `genos-weapons --gates`: `travel` on the unclamped values |
| A moving part crosses the receiver, stock or cover at any tick | `intersections`: triangle crossings of each role's parts against its `clear_of` parts over the full cycle |
| The bolt locks open early, late, or with no magazine | `lock_open` |
| A reload chambers a round it should not, or needs a rack it should not | `reloads` |
| A casing leaves to the left or toward the face | `casings`: direction and the least distance to the eye and cheek over 0.5 s |
| A role bone, a part or a socket is missing in the mesh | `rig` |
| A gate that cannot fail | `genos-weapons --calibrate`: breaks each gate and expects FAIL |
| The pose at a tick | `genos-weapons --dump`: per tick, the state, every role value, every bone transform and every casing |
| The live state in the viewer | `editor_viewer` reply `weapon` (state, role values, last outcome, event log) |

Tunables are the `.weapon` fields: travel, rest, axis, pivot, follow maps, `lock_value`, detents, cycle shares and time, action times, ejection cone, speed, spin, restitution, lifetime, the face clearance. They are data; an agent edits the file and runs the gates.

## Limits

- The motion is kinematic. The pistol barrel tilts but does not translate with the slide for the first 3 mm. The hammer has no geometry on the M4 (it is inside the lower), and the M17-class pistol has no hammer (striker fired).
- After a dry fire the hammer shows down only during that action.
- The M4 carrier runs back into a slot in the receiver's right wall; the forward-assist plunger is modelled into that slot, out of sight, and is not on the carrier's `clear_of` list.
- Jams, malfunctions and the action layer (hands on the grab sockets) are out of scope.

## Records

- Mechanism data and gates: `crates/weapons/src/{mechanism,gates}.rs`; rules tests: `crates/weapons/tests/rules.rs`.
- Viewer: `crates/scene-program/src/weapon_view.rs`, `crates/editor-dock/src/window/viewer_panels.rs`.
- Assets: `assets/weapons/*.weapon`; rig: `assets/source/m4/build/rig.py`.
