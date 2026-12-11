# debug/weapons

`genos-weapons`, the weapons debug binary. It is headless: it drives the weapon state model, writes the mechanism pose per tick, and runs the gates. The record is `docs/systems/weapons.md`.

```
cargo run --release -p genos-weapons-debug -- --weapon assets/weapons/m4_rifle.weapon --gates
cargo run --release -p genos-weapons-debug -- --weapon assets/weapons/m4_rifle.weapon --calibrate
cargo run --release -p genos-weapons-debug -- --weapon assets/weapons/pistol.weapon --dump --events "rack@0.05,fire@1.0"
cargo run --release -p genos-weapons-debug -- --weapon assets/weapons/m4_rifle.weapon --dump --start last --events "fire@0.1"
```

## Hand actions

`genos-weapons --weapon FILE --hand KIND --clips SET [--start STATE]` plays a hand action on the mechanism alone, timed by the human clip's markers: `rack`, `release`, `mag_tactical`, `mag_empty`, or `reload` (the change the `--start` state asks for). It prints the markers, each event with its outcome, the state after and a travel gate (PASS or FAIL), and writes per tick (60 Hz) the reach windows, the carry, every role value and the state to `OUT/<name>_hand_<KIND>.jsonl`.

    genos-weapons --weapon assets/weapons/m4_rifle.weapon --start empty --hand reload --clips assets/anims/humanoid_combat.clips
    genos-weapons --weapon assets/test/weapons/test_side_rifle.weapon --hand rack --clips assets/anims/humanoid_combat.clips

## Arguments

| Argument | Meaning |
|---|---|
| `--weapon FILE` | The `.weapon` document. Required. |
| `--mesh FILE` | The mesh document; default: the one the weapon names, from `--root`. |
| `--gates` | Run every gate. One line each; exit 1 on a failure. |
| `--calibrate` | Break each gate on purpose and check that it fails (`CAUGHT`). Exit 1 when one is not caught. |
| `--dump` | Write `OUT/<name>_pose.jsonl`: per tick, the events, the state, each role value, each bone transform (`rot` `[x, y, z, w]`, `trans`) and each live casing. Prints each event and the state after it. |
| `--events LIST` | The dump's scenario: `EVENT@SECONDS`, comma separated. Events: `fire`, `release`, `mag_out`, `mag_in[:ROUNDS]`, `rack`, `bolt_catch`, `selector:NAME`. Default: the gates' full cycle. |
| `--start STATE` | `loaded` (default), `empty` (locked back on an empty magazine), `last` (one round chambered, magazine empty). |
| `--end SECONDS` | The dump's length; default 0.3 s after the last event. |
| `--out DIR` | Output folder; default `./genos-debug/weapons`. |
| `--root DIR` | Where asset paths start; default the current folder. |

No environment variable mirrors these arguments.

## Gates

| Gate | Passes when | Calibration (must fail) |
|---|---|---|
| `travel` | every unclamped role value stays inside its travel over the full cycle | a follower map 1.5 times its travel |
| `intersections` | no triangle of a role's parts crosses a part on its `clear_of` list at any tick | the pulled part moves down instead of back |
| `lock_open` | a loaded weapon fires exactly its capacity, locks open on the last shot only; with no magazine it closes | a state model whose bolt never locks |
| `reloads` | tactical: ready after the magazine; empty: refused until the bolt catch or a rack, then ready | a magazine that chambers a round |
| `casings` | 64 casings leave toward -x (the right) and keep the face clearance from the eye and the cheek | a casing thrown straight back; a casing thrown left |
| `port_view` | rays from the right through the ejection-port socket see: at rest the cover; bolt forward and the cover open the bolt carrier group; bolt locked back on an empty magazine the empty receiver (the ray through the port centre reaches 15 mm or more past the port), the chamber (a ray from 6 mm over the port to the `barrel_extension`'s rear face hits it) and the follower of the mesh's default magazine (a ray from the same point to the follower's top hits it). The mesh from before the hollow receiver fails: a wall 4.6 mm behind the port, no chamber, no follower | the cover never opens; the bolt locks forward |
| `port_casings` | 64 casings keep their radius clear of the open cover over their first 50 ms | casings thrown down into the cover |
| `rig` | every role bone, rig part and mechanism socket is in the mesh | (a missing bone fails by name) |

The full cycle: one round in the magazine and one chambered; fire, fire the last round, magazine out, a full magazine in, bolt catch, rack, then each selector detent.
