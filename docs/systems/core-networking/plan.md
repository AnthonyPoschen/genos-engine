# Core networking plan

Status: **proposed** (11 Dec 2026). This is a plan. It is not a system record. Anthony Poschen reviews it before any networking code. The commit that adds the first networking crate writes `docs/systems/networking.md` from this plan.

Every other system plan reads this file first. [The systems index](../README.md) says so, and when a name here differs from another plan, this file wins.

## Goal

A game can run one **server** and many **clients** over UDP. The server simulates a 16 km × 16 km streamed world. Each client sees, predicts, and hears only the part of that world that is relevant to it. An agent can observe every part of the session through the same MCP command set that the other systems use.

## Why now

The engine plans already name this file as the owner of the session, the socket, `NetId`, `InputFrame`, the snapshot ring, interest, bandwidth, and the session debug binary ([physics plan](../physics/plan.md), [asset plan](../assets/plan.md), [Scene ECS](../ecs-scene.md), [UI plan](../ui/plan.md), [rendering extras plan](../rendering/extras-plan.md)). The file did not exist. The [world plan](../world/plan.md) adds stream cells, and interest must follow those cells. Thus the contract is written first. The large-world phases each state their five lines against it.

## Inventory

- **Closed draft, PR #14** (`cursor/core-networking-plan-c247`, 12 Oct 2026, not merged). It is a 54-decision co-design of entities, replay, live edit, mods, and lockdown. This plan keeps its tick numbers, its datagram idea, and its step order. It does not adopt its open decisions D1 to D54. Those stay open and are listed under [Open decisions](#open-decisions).
- **Physics plan.** It fixes the server as the only state authority, a 1/60 s tick, 20 Hz snapshots, owned-body prediction with a 128-tick ring, a 100 ms interpolation delay, quantized poses, and `replicated_checksum`. This plan keeps all of them.
- **Scene ECS** (`genos-ecs`, [ADR 0032](../../adr/0032-scene-ecs-and-transform-hierarchy.md)). Each component cell stores the tick of its last write and encodes itself to bytes. That is the dirty bit and the field codec this plan uses.
- **Job system** ([ADR 0031](../../adr/0031-job-system.md)). Serial mode is the server tick and the replay.
- **Asset plan.** `AssetId`, subset hashes, `LoadProfile::Sim`, `missing_subsets`, and the relevancy set.
- **Agent endpoint.** The loopback MCP session stays the live-scene path for agents. It is not the game network.

There is no networking code in the tree. There is no UDP socket.

## Names

These names are locked. Other plans that use a different word change to these words when they next change.

| Name | Meaning | Replaces |
|---|---|---|
| **Server** | The runtime process that is the only writer of replicated state. It can be headless. | "authority runtime" (UI plan, PR #14) |
| **Client** | A runtime process that a player uses. It predicts its owned body and interpolates the rest. | "player runtime" (UI plan, PR #14) |
| **Listen server** | A server that also has a local client in the same process (`LoadProfile::Listen`). | — |
| **Connection** | One client joined to one server. `ConnectionId(u16)`. | — |
| **Tick** | One fixed simulation step, `1/60` s. A `u32` counter. | — |
| `NetId` | The server-assigned id of a replicated entity. `{ index: u32, generation: u32 }`. For an entity from the shared scene file it equals that file's scene handle. | `EntityId` (UI plan, PR #14) |
| `InputFrame` | One tick of sampled actions from one owner: `tick`, `sequence`, the action values, and the aim tick. | `InputCommand` (UI plan, PR #14) |
| **Snapshot** | The replicated components one connection needs for one tick, delta-encoded against a snapshot that the client acknowledged. | — |
| **Notice** | A reliable, ordered message (spawn data, a bond break, a chat line, an agent edit). | — |
| **Interest** | The set of `NetId`s a connection may receive. | — |
| **Relevancy** | The `AssetId`s that interest references ([asset plan](../assets/plan.md)). | — |
| **Interest cell** | A stream cell that is in a connection's interest radius. | "sector" (PR #14) |

The crates are `genos-net` (codec, link, session, interest) and `genos-server` (the headless server binary). The debug binary is `debug/networking`, package `genos-net-view`. A crate that does not replicate does not depend on `genos-net`.

## Constants

| Constant | Value | Source |
|---|---|---|
| `SIM_HZ` | 60 | physics plan |
| `SNAPSHOT_EVERY` | 3 ticks (20 Hz) | physics plan, PR #14 |
| `INTERP_TICKS` | 6 ticks (100 ms) | physics plan |
| `PREDICT_HISTORY` | 128 ticks | physics plan |
| `SNAPSHOT_HISTORY` | 32 snapshots | PR #14 |
| `REWIND_TICKS` | 16 ticks (267 ms) | PR #14 |
| `MTU_BYTES` | 1200 | IPv6 minimum MTU less headers |

These are defaults of `NetSettings`, except `SIM_HZ`. A change of `SIM_HZ` changes every replay hash. It stays a constant.

## Architecture

### Authority

The server is the only writer of replicated state. A client sends `InputFrame`s and notices. The server validates each input value (range, rate, the owner) and applies it at its tick. A client never writes another client's state. Input authority for one body can move from the server to a client and back. State authority does not move.

### Transport

The socket is `std::net::UdpSocket`. That is the standard library over BSD sockets and Winsock, which [ADR 0007](../../adr/0007-native-calls-go-to-the-system-and-vulkan.md) permits. No networking crate is added. `tokio` stays rejected.

One datagram is at most `MTU_BYTES`. A datagram has a header (protocol version, connection id, packet sequence, acknowledged sequence, an ack bit field of 32 earlier packets) and one or more blocks: a snapshot part, input frames, or notices.

- **Snapshots** are unreliable. A lost snapshot is not resent. The next snapshot is a delta against the newest snapshot the client acknowledged.
- **Input frames** are unreliable and redundant. Each client packet carries the last 4 `InputFrame`s, so one lost packet loses no input.
- **Notices** are reliable and ordered. The sender resends a notice until the ack bit for a packet that carried it arrives.

The handshake sends the protocol version, the game id, and the hash of the content manifest. A mismatch refuses the connection with a reason that the client prints.

### Snapshots

A snapshot holds, for each `NetId` in interest that changed since the baseline: a flag byte (spawn, despawn, pose, component), then the dirty components. The ECS write tick decides what is dirty. An asleep body with an unchanged sleep bit sends nothing.

Positions on the wire are **absolute** `i32` millimetres. That range is ±2 147 km. A 16 km world fits with margin. Thus the world needs no origin message. The `Origin` record in the physics plan stays for an orbit or a space game only. Rotations are smallest-three quaternions (`3 × i16`). Velocities use the physics plan's units. [ADR 0048](../../adr/0048-64-bit-world-positions-camera-relative-rendering.md) makes the server's `f64` position the value that is quantized.

### Interest and relevancy

Interest follows the stream cells of [ADR 0049](../../adr/0049-stream-cells-and-shared-ref-counted-residency.md).

1. The server keeps, for each stream cell, the list of replicated entities whose position is in that cell. An entity that moves to another cell moves to that list on the same tick.
2. A connection's **interest cells** are the cells whose bounds are within `interest_radius_m` of that connection's view body.
3. An entity in an interest cell is in interest when its class distance allows it. `NetClass` sets `cull_distance_m` per class (for example, a person at 500 m, a vehicle at 2 000 m, an aircraft at 4 000 m). An entity with `always_relevant` (game state, a team marker) is always in interest.
4. An entity that leaves interest stays for `relevancy_hold_ticks`. Then the server sends a despawn. This stops churn at the edge.
5. The priority of an in-interest entity is the accumulated priority since it was last sent, scaled by distance and by the view cone. The snapshot writes entities in priority order until `snapshot_bytes` is spent. Spawns and despawns are written even when the budget is spent.

The server's **residency** is the union of all interest cells plus `sim_radius_m` around each view body. The server loads `LoadProfile::Sim` data for those cells only. A client's residency is its own camera need ([world streaming](../world-streaming.md)) restricted to relevancy.

### Prediction and rollback

The client predicts only its owned view body, and later the vehicle it drives. Each client tick samples the action map once into an `InputFrame`. The client steps the owned body and stores the pose in a 128-tick ring.

When a snapshot for tick `T` arrives, the client compares the quantized server pose with the prediction at `T`. On a mismatch it restores the server pose and replays `InputFrame`s `T+1 …` now, for that body only. Rhai does not run inside the replay. Other entities interpolate between the two snapshots that bracket `now - INTERP_TICKS`.

Hit tests for hitscan weapons run on the server against hit volumes rewound to the shooter's aim tick, at most `REWIND_TICKS` back ([weapons](../weapons.md) owns the weapon state).

### Determinism

Same-process determinism is required. Two worlds with the same spawns, the same content, and the same `InputFrame` sequence produce the same `replicated_checksum`. The server tick uses the job system's serial mode. Cross-platform bit identity of `f32` and `f64` math is not required. Peers compare quantized values.

### Headless server

`genos-server` opens no window, no Vulkan device, and no audio device. It loads `LoadProfile::Sim`: collision, navigation tiles, the terrain heightfield, and gameplay data. It streams those cells as interest moves. Its MCP listener is the same command catalogue, on its own port.

## What other systems give this plan

Each system record states five lines. This table is the short form for the systems the world plan touches.

| System | Replicated state | Authority | Prediction / rollback |
|---|---|---|---|
| Physics | Quantized pose, velocity, sleep bit, vehicle block | Server | Owned body only |
| Scene ECS | `NetId`, root pose, parent `NetId`, prefab hash | Server | None (follows physics) |
| Assets | `AssetId` and subset hashes for interest | Server lists, client loads | None |
| World streaming | Nothing. Each peer computes its own residency. The server sends interest. | Server for interest, each peer for residency | None |
| Terrain | The terrain content hash. Runtime edits (craters) as notices. | Server | None |
| Foliage and wind | The global wind and weather values. Instances are content. | Server for global values | None |
| Navigation | `Navigation intent` for agents in interest | Server | None |
| Audio | Nothing. A sound plays from replicated events. | — | None |
| Lighting | Time of day, the sun clock values, and lamp state as components | Server | None |

## Observability

`debug/networking` (package `genos-net-view`) runs one server world and N client worlds in one process. Each link is a seeded `LinkConfig` with latency, jitter, and loss. It uses the shared scaffolding in [Debugging](../debugging.md): the scene picker, presets, reset, replay, screenshots and metrics, live sliders, a guided-review panel, and the headless CLI and MCP drive.

| Failure mode | Probe |
|---|---|
| A client's owned body corrects often | `net_metrics.prediction_error_mm` (p50, p99), `rollbacks`, `replayed_ticks` |
| A snapshot overflows its budget | `net_metrics.bytes_per_snapshot`, `records_deferred` |
| An entity pops in or out at the interest edge | `net_metrics.interest_enter`, `interest_leave`, view mode `interest` (cells and entities per connection) |
| Two peers disagree | `replicated_checksum` per tick on the server and each client, `net_dump` of one `NetId` on each |
| Lost input | `net_metrics.input_late`, `input_missing` |
| A notice is stuck | `net_metrics.notices_unacked`, oldest age |
| The server tick is over budget | `net_metrics.tick_ms` (p50, p99), `ticks_behind` |
| The link is bad | `rtt_ms`, `loss_pct`, `jitter_ms` per connection |

`net_snapshot` writes the session state (server world, client rings, link seeds) as JSON. `net_restore` reads it back, so a desync reproduces.

## Settings

`NetSettings` implements `EngineSettings` ([settings principles](../../engine/settings-principles.md)). Keys: `snapshot_every`, `interp_ticks`, `snapshot_bytes`, `input_redundancy`, `interest_radius_m`, `sim_radius_m`, `relevancy_hold_ticks`, and, in debug builds, `link_latency_ms`, `link_jitter_ms`, `link_loss_pct`, `link_seed`. The MCP commands are `get_net_settings`, `set_net_settings`, `net_metrics`, `net_dump`, `net_snapshot`, and `net_restore`. Launch arguments: `--server`, `--connect ADDR`, `--port N`, `--interest-radius M`. `GENOS_NET_PORT` mirrors `--port` and applies only when the argument was omitted.

## The five lines for networking itself

- Replicated state: the session header, acks, snapshots, input frames, notices. Each system's table row above is its payload.
- Authority: the server, for all replicated state and for interest.
- Prediction / rollback: the client's owned body, by restore and replay. Nothing else rolls back.
- Determinism: same-process, by `replicated_checksum`. Quantized values cross machines.
- Headless server: `genos-server`, `LoadProfile::Sim`, no window, no Vulkan, no audio.

## Steps

One step is one commit with a headless test. The tests do not bind a socket until N9.

| Step | Change | Test |
|---|---|---|
| N1 | `genos-net` crate: `NetId`, `InputFrame`, constants, `NetSettings` | `net_settings_round_trip` |
| N2 | Fixed tick accumulator on real frame `dt` | `ten_frames_of_25_ms_run_15_ticks` |
| N3 | Dirty tick and the snapshot delta codec over `genos-ecs` cells | `a_delta_against_the_baseline_restores_the_world` |
| N4 | Seeded lossy link in memory | `the_same_seed_drops_the_same_packets` |
| N5 | Acks, redundant input, reliable notices | `a_notice_arrives_once_under_20_percent_loss` |
| N6 | Owned-body prediction and replay (physics contract) | `owned_body_reconciles_after_a_dropped_input` |
| N7 | Interpolation buffer | `a_remote_body_is_drawn_at_now_minus_6_ticks` |
| N8 | Interest by stream cell, class distance, hold | `an_entity_beyond_its_class_distance_is_not_sent` |
| N9 | Priority accumulator and byte budget | `a_full_budget_defers_far_records_first` |
| N10 | UDP edge, handshake, content hash | `a_manifest_mismatch_refuses_the_connection` |
| N11 | `genos-server` headless process | `the_server_runs_600_ticks_without_a_device` |
| N12 | `debug/networking` with the probes above | `genos-net-view --check` writes `./genos-debug/networking/metrics.json` |
| N13 | Server residency follows interest cells | `a_cell_no_connection_needs_unloads_after_the_hold` |

N8 and N13 wait for the stream cell index (world plan phase W2). N1 to N7 do not.

## Exit tests

- 64 clients, 10 000 replicated entities, links at 100 ms ± 20 ms and 2 % loss, 10 minutes: p99 prediction error ≤ 50 mm, no stuck notice, server tick p99 ≤ 8 ms on the owner's PC.
- A client that walks from one corner of the 16 km map to the other sees no entity pop inside its class distance (`interest_enter` happens outside 90 % of that distance).
- Per-connection send rate ≤ `snapshot_bytes × 20` bytes/s with the default 4 096 bytes per snapshot (80 KB/s).

## Open decisions

These are not decided here.

1. The replay file format and the killcam (PR #14 D1 to D19).
2. Live edit, save-back, and the agent tool over a live session (PR #14 D20 to D37).
3. Lockdown, grants, mods, and session modes (PR #14 D38 to D54).
4. Encryption and authentication of the datagram.
5. Client prediction of a driven vehicle (physics plan: after the owned-body test is green).
6. Removal of "Gameplay networking waits" from `docs/architecture.md` and the rubric. That happens when Anthony accepts this plan.

## References

- Timothy Ford, "Overwatch Gameplay Architecture and Netcode", GDC 2017.
- Yahn Bernier, "Latency Compensating Methods in Client/Server In-game Protocol Design and Optimization", Valve, 2001.
- Quake 3 Arena snapshot delta (id Software, 1999), as described by Fabien Sanglard, "Quake 3 Source Code Review: Network Model".
- Glenn Fiedler, "Networked Physics" and "Snapshot Compression", gafferongames.com, 2014–2015.
- Unreal Engine, "Replication Graph" and "Iris" documentation (interest by spatial grid and per-class cull distance).
- Photon Fusion documentation (server state authority, moving input authority).
- GGPO (Tony Cannon): restore and replay, applied here to one owned body.
- [Physics plan](../physics/plan.md), [asset plan](../assets/plan.md), [Scene ECS](../ecs-scene.md), [world plan](../world/plan.md).
