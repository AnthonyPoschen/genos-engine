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
- **Hand actions.** One human clip per action type, shared by every weapon of that type: `rack_handle` (an AR-style charging handle), `rack_slide` (a pistol), `bolt_catch_press` and `slide_release`, `mag_change_tactical` and `mag_change_empty` (which ends with the bolt catch or the slide release). The clip carries an `action` object in its clip set: markers (`grab`, `pull`, `release`, `seat`, `press`), reach windows (a grip purpose `handle`, `magazine` or `release`, the times the left hand's IK rises, holds and falls, and the wrist's offset in the grip socket's frame) and the window in which the hand carries the magazine. The `.weapon` file maps each action kind to its clip and each grip purpose to its own socket (`hands`). The IK target is the weapon's grab socket as the part moves now, so one clip fits a top charging handle and a side one. Past a window's `off` the target stays where the grip was (the hand has let go; the part springs home alone); two windows that cross slide the target from one grip to the next.
- **Events at the markers.** A rack fires `Rack` at `grab`, and the clip's `pull` and `release` time the pull (`motion::HandTiming`: the hand holds the part at full travel until `release`, then the spring runs it home). A release fires `BoltCatchRelease` at `pull`. A magazine change fires `MagOut` at `grab` (the magazine then rides the hand) and `MagIn` at `seat`; the empty change fires `BoltCatchRelease` at `press`. The reload follows the state (`hands::reload_plan`): a round chambered and the bolt forward is the tactical change (no rack); the bolt held open is the empty change; an empty chamber with the bolt forward is a magazine (when none is in, or it is empty) then a rack.
- **The held weapon.** `crates/scene-program/src/held_weapon.rs` (`HeldWeapon`) plays the mechanism on the character. Each animator tick: `pre_tick` (the clock moves by the tick's seconds; the events of a playing hand action fire; the `action_grip` socket and the `reach` parameter go to the animator), the animator's tick, then `post_tick` (the magazine goes into the hand; a shot throws its casing from the port in model space). `part_frames` gives each role bone's frame. The animator's `action` layer is a one-shot layer (`Animator::play`): it blends in, plays the clip once and blends out before its end. The off hand's IK gives way to it (`yield_to`); the `action_hand` IK reaches the grip by `reach`.
- **Casings and muzzle.** A fire event spawns a casing at the ejection-port socket at `eject_at` of the cycle. Its direction, speed and tumble come from a SplitMix64 stream seeded by the shot count, so each client throws the same casing without a message. It falls under gravity, bounces on a ground plane, and fades over the last quarter of its life. The muzzle event is the muzzle socket at the shot's tick; the viewer shows a flash marker there for 30 ms. There is no flash effect in the renderer yet.

## Game use

- The mesh viewer's Weapon drawer (and `editor_viewer` `viewer_view` `weapon`) plays a weapon document alone: state, actions, a slider per part. See `skills/hard-surface-weapons/SKILL.md`.
- A character holds the weapon by its sockets (`grip_r`, `foregrip_l`). The grab sockets (`charging_handle_grab`, `slide_grab`, `bolt_catch_button`, `mag_release_button`) ride on their role bones, so a hand IK target follows the part.
- On a character, the viewer adds a joint per role bone of each held weapon option, its casings and its flash (`held::dress`), and plays the worn weapon with the animator. The Weapon drawer and `viewer_view {weapon: {action}}` work on the held weapon too: `fire`, `empty`, `reload`, `rack`, `release`, `selector`, `reset`; a hand action starts on the animator's next tick. A game keeps a `HeldWeapon` per armed character and calls it around the animator's tick.

## Networking

- Replicated state: rounds in the magazine (or none), chamber, bolt, selector, port cover, trigger reset, current action and its start tick, shot count: 17 bytes (`net::encode`).
- Authority: the server.
- Prediction / rollback: the client predicts its own fire and hand actions at once (`net::Predictor::input`) and reconciles on each server state (`reconcile`: the server's state, then the inputs after its tick again).
- Determinism: integer state and integer ticks; the motion and the casing are functions of the state, the tick rate and the shot count. `net::hash` is FNV-1a over the encoded state. A hand action's events come from its clip's markers (data every client has) and its start tick: the same state on every client.
- Headless server: the state model and the gates run with no renderer and no mesh (`genos-weapons --gates` reads the mesh only for the geometry gates). Casings and the flash are cosmetic and local. A server plays a hand action's events from the clip set's `action` objects alone (`hands::events`, `genos-weapons --hand`): no skeleton, no animator.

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
| The live state in the viewer | `editor_viewer` reply `weapon` (state, role values, last outcome, event log; on a character also `hand` (kind, clip, time), `reach` (grip, weight), `origin` and `reach_target` in model space) |
| A hand action fires its events at the wrong time, or leaves a part out of its travel | `genos-weapons --hand KIND --clips SET`: the clip's markers, each event and its outcome, a travel gate, and per tick the reach, every role value and the state |
| The hand leaves the moving grip, a reload plays the wrong change, a layer or IK transition pops | `held_weapon_gates.rs` (dressed soldier): the wrist within 1 cm of the drawn grip while a window holds (M4, the side-handle fixture, the pistol), the reload rules, joint speed change at most 2 degrees a tick, travel; calibrations: IK off, a wrong grip socket, one-tick ramps, a cut travel |

Tunables are the `.weapon` fields: travel, rest, axis, pivot, follow maps, `lock_value`, detents, cycle shares and time, action times, ejection cone, speed, spin, restitution, lifetime, the face clearance. They are data; an agent edits the file and runs the gates.

## Limits

- The motion is kinematic. The pistol barrel tilts but does not translate with the slide for the first 3 mm. The hammer has no geometry on the M4 (it is inside the lower), and the M17-class pistol has no hammer (striker fired).
- After a dry fire the hammer shows down only during that action.
- The M4 carrier runs back into a slot in the receiver's right wall; the forward-assist plunger is modelled into that slot, out of sight, and is not on the carrier's `clear_of` list.
- Jams and malfunctions are out of scope.
- The hand action is local: the state's events replicate, but the hand action's kind and start tick are not in the 17-byte state yet, so a remote client sees the parts move and the magazine change without the arm (NOT FIXED).
- The IK places the wrist only; the hand's turn is the clip's (authored on the reference weapon). On the side-handle fixture the wrist is on the handle and the hand keeps the M4 grip's turn.
- With no magazine in, the hand carries nothing out: the empty magazine model still hangs at its full travel until the new one goes in.

## Records

- Mechanism data and gates: `crates/weapons/src/{mechanism,gates}.rs`; rules tests: `crates/weapons/tests/rules.rs`.
- Viewer: `crates/scene-program/src/weapon_view.rs`, `crates/editor-dock/src/window/viewer_panels.rs`.
- Hand actions: `crates/weapons/src/hands.rs` (tests `crates/weapons/tests/hands.rs`), `crates/scene-program/src/held_weapon.rs`, the one-shot layer in `crates/scene/src/animator.rs`; clips `tools/character/soldier_a3/actions.py`; gates `crates/scene-program/src/held_weapon_gates.rs`; side-handle fixture `debug/weapons/fixtures/side_rifle.py`.
- Assets: `assets/weapons/*.weapon`; rig: `assets/source/m4/build/rig.py`.
