# Core networking plan

Status: **proposed** (11 Dec 2026). Anthony answered the plan questions on 11 Dec 2026: lossless positions on the wire, 30 Hz snapshots, 128 players per server, dedicated and peer-to-peer, and the open PR #14 decisions can wait. This is a plan. It is not a system record. Anthony Poschen reviews it before any networking code. The commit that adds the first networking crate writes `docs/systems/networking.md` from this plan.

Progress: N1 to N7, the byte budget of N9, the UDP socket of N10, and the `debug/networking` harness of N12 are in `genos-net` and `genos-net-view`. The record, the measured bandwidth, and the departures from this plan are in [Networking](../networking.md).

Every other system plan reads this file first. [The systems index](../README.md) says so, and when a name here differs from another plan, this file wins.

## Goal

A game can run one **server** and 100 or more **clients** over UDP, on a dedicated server or with one peer as the host. The server simulates a 16 km × 16 km streamed world. Each client sees, predicts, and hears only the part of that world that is relevant to it. An agent can observe every part of the session through the same MCP command set that the other systems use.

## Why now

The engine plans already name this file as the owner of the session, the socket, `NetId`, `InputFrame`, the snapshot ring, interest, bandwidth, and the session debug binary ([physics plan](../physics/plan.md), [asset plan](../assets/plan.md), [Scene ECS](../ecs-scene.md), [UI plan](../ui/plan.md), [rendering extras plan](../rendering/extras-plan.md)). The file did not exist. The [world plan](../world/plan.md) adds world cells, and interest must follow those cells. Thus the contract is written first. The large-world phases each state their five lines against it.

## Inventory

- **Closed draft, PR #14** (`cursor/core-networking-plan-c247`, 12 Oct 2026, not merged). It is a 54-decision co-design of entities, replay, live edit, mods, and lockdown. This plan keeps its tick numbers, its datagram idea, and its step order. It does not adopt its open decisions D1 to D54. Those stay open and are listed under [Open decisions](#open-decisions).
- **Physics plan.** It fixes the server as the only state authority, a 1/60 s tick, 20 Hz snapshots (this plan changes them to 30 Hz), owned-body prediction with a 128-tick ring, a 100 ms interpolation delay, quantized poses, and `replicated_checksum`. This plan keeps all of them.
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
| **Listen server** | A server that also has a local client in the same process (`LoadProfile::Listen`). The peer-to-peer host. | — |
| `NetPos` | A replicated position in units of 2⁻¹⁶ m, `i64` per axis. Equal, bit for bit, to the server's snapped `f64` position. | `i32` millimetres (physics plan) |
| **Connection** | One client joined to one server. `ConnectionId(u16)`. | — |
| **Tick** | One fixed simulation step, `1/60` s. A `u32` counter. | — |
| `NetId` | The server-assigned id of a replicated entity. `{ index: u32, generation: u32 }`. For an entity from the shared scene file it equals that file's scene handle. | `EntityId` (UI plan, PR #14) |
| `InputFrame` | One tick of sampled actions from one owner: `tick`, `sequence`, the action values, and the aim tick. | `InputCommand` (UI plan, PR #14) |
| **Snapshot** | The replicated components one connection needs for one tick, delta-encoded against a snapshot that the client acknowledged. | — |
| **Notice** | A reliable, ordered message (spawn data, a bond break, a chat line, an agent edit). | — |
| **Interest** | The set of `NetId`s a connection may receive. | — |
| **Relevancy** | The `AssetId`s that interest references ([asset plan](../assets/plan.md)). | — |
| **Interest cell** | A world cell that is in a connection's interest radius. | "sector" (PR #14) |

The crates are `genos-net` (codec, link, session, interest) and `genos-server` (the headless server binary). The debug binary is `debug/networking`, package `genos-net-view`. A crate that does not replicate does not depend on `genos-net`.

## Constants

| Constant | Value | Source |
|---|---|---|
| `SIM_HZ` | 60 | physics plan |
| `SNAPSHOT_EVERY` | 2 ticks (30 Hz) | Anthony, 11 Dec 2026 (the physics plan and PR #14 had 3 ticks, 20 Hz) |
| `INTERP_TICKS` | 6 ticks (100 ms, three snapshots) | physics plan |
| `PREDICT_HISTORY` | 128 ticks | physics plan |
| `SNAPSHOT_HISTORY` | 32 snapshots (1.07 s) | PR #14 |
| `NET_GRID` | 2⁻¹⁶ m | Anthony, 11 Dec 2026: lossless positions |
| `MAX_PLAYERS` (default) | 128 dedicated, 32 listen server | Anthony, 11 Dec 2026 |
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

A snapshot holds, for each `NetId` in interest that changed since the baseline: a change mask, then the dirty components. The ECS write tick decides what is dirty. An asleep body with an unchanged sleep bit sends nothing.

### Positions on the wire: lossless

Decision (Anthony, 11 Dec 2026): the client holds **exactly** the server's world position. Nothing drifts or jitters between them. `i32` millimetres is rejected.

- **The grid.** A replicated position lies on a fixed-point grid of 2⁻¹⁶ m (15.3 µm). The server snaps each replicated body's `f64` position ([ADR 0048](../../adr/0048-64-bit-world-positions-camera-relative-rendering.md)) to that grid at the end of every tick. Every multiple of 2⁻¹⁶ m below 2³⁷ m is exact in `f64`. Thus the `f64` value and the integer `NetPos { x: i64, y: i64, z: i64 }` (units of 2⁻¹⁶ m) are the same number, and the conversion is lossless both ways.
- **The full form.** A spawn, or a record against no baseline, writes the world cell index (`2 × i16`), the offset in the cell on X and Z (`2 × u24`, 0 to 256 m), and Y (`i32`, ±32 768 m). That is 112 bits.
- **The delta form.** Otherwise the record writes, per axis, `new - baseline` in grid units: a zigzag value with a 5-bit length prefix, then that many bits. An axis that did not change costs 1 bit. A cell crossing needs no special case, because the delta is on the absolute `NetPos`.
- **Rotation and velocity.** The server snaps the orientation to the smallest-three grid (`3 × i16` plus a 2-bit index) and rebuilds the largest component with `sqrt`, which IEEE 754 rounds exactly on every platform. It snaps velocity to 2⁻¹⁶ m/s. Both are delta-encoded the same way. Client and server then hold the same bits.
- **Cost of the snap.** At most 7.6 µm per axis per tick, round to nearest. A body at 0.05 m/s moves 54 grid steps per tick.
- **Baseline age.** The baseline is the newest snapshot the client acknowledged. When the client has acknowledged nothing for `SNAPSHOT_HISTORY` snapshots (1.07 s), the server writes the full form.

The `Origin` record in the physics plan stays for an orbit or a space game only. The physics plan's `i32` millimetre row is replaced by this section.

### Bandwidth

The numbers are a model, not a measurement. N9 and N12 measure them.

**One record.** A moving player against a baseline 100 ms old (running at 6 m/s): `NetId` delta 8 bits, change mask 6 bits, position 60 bits (two horizontal deltas of 22 bits, a vertical delta of 15 bits, a cell bit), rotation 44 bits, velocity 36 bits, player state (aim, weapon, animation, health) 24 bits on average. About **178 bits, rounded to 24 bytes**. A still entity costs 0 bytes. A spawn costs about 40 bytes. Without the delta and the bit packing (absolute `i64` position, full rotation and velocity), the same record is about 60 bytes.

**Overhead.** 44 bytes per datagram (28 IPv4 and UDP, 16 header). One datagram is at most 1 200 bytes.

| Case, 30 Hz snapshots | Records per snapshot | Bytes per snapshot | Per client, down | 128 clients, server up |
|---|---|---|---|---|
| Spread out: 16 players and 40 moving objects in interest | 56 | 1 344 + 88 = 1 432 | 43 KB/s (0.34 Mbit/s) | 5.5 MB/s (44 Mbit/s) |
| Battle, capped by `snapshot_bytes` = 3 600 | 150 of 200 (the rest next snapshot) | 3 600 + 132 = 3 732 | 112 KB/s (0.90 Mbit/s) | 14.3 MB/s (115 Mbit/s) |
| Battle, no cap: 100 players and 100 moving objects | 200 | 4 800 + 220 = 5 020 | 151 KB/s (1.2 Mbit/s) | 19.3 MB/s (154 Mbit/s) |
| Battle, no delta and no bit packing | 200 | 12 000 + 440 | 373 KB/s (3.0 Mbit/s) | 47.8 MB/s (382 Mbit/s) |

Client to server: 30 packets per second, each with 4 `InputFrame`s (2 new, 2 redundant) of 12 bytes plus 44 bytes overhead, is **2.8 KB/s** per client and 0.35 MB/s at the server for 128 clients.

**What keeps it bounded.**

1. Still entities send nothing.
2. Delta and bit packing cut a moving record from about 60 to about 24 bytes.
3. `snapshot_bytes` caps every snapshot. The priority accumulator sends the nearest and most-viewed entities first. A deferred entity gains priority and goes in a later snapshot, so a far player updates at 15 Hz instead of 30 Hz in a battle.
4. Interest limits the record count by class distance, and `max_relevant` caps it per connection.
5. The baseline age is bounded by `SNAPSHOT_HISTORY`, so the full form is rare.

### Scale: 100 and more players

The design target is **128 players** on one dedicated server, with 10 000 replicated entities.

| Resource | Budget for 128 players |
|---|---|
| Server tick at 60 Hz (16.7 ms) | p99 ≤ 10 ms: simulation ≤ 6 ms, snapshot encode ≤ 1 ms wall (per-connection jobs; each connection's bytes are independent, so the order of jobs does not change them), socket ≤ 0.5 ms |
| Snapshot encode, one connection | ≤ 25 µs |
| Interest per connection | `max_relevant` = 1 024 entities |
| Server memory, session | Entity history 32 × 64 bytes × 10 000 = 20 MB; per connection ≤ 64 KB (acks, priorities) = 8 MB |
| Server memory, world | ≤ 2 MB per world cell at `LoadProfile::Sim` (heights 132 KB, colliders, navigation tiles, gameplay). The whole 16 km map (4 096 cells) fits in 8 GB, so a server never thrashes cells |
| Server upload | 44 to 115 Mbit/s (the table above) |

### Dedicated server and peer-to-peer

Both must work (Anthony, 11 Dec 2026). The code is the same. Only the process layout changes.

- **Dedicated.** `genos-server` runs on a host machine with no window. All players are clients.
- **Peer-to-peer.** One peer hosts: it runs the server in its own process (a **listen server**, `LoadProfile::Listen`) and its own client over an in-memory link. The other peers are clients of that host. There is still one authority, so the prediction, interest, and snapshot code does not change.
- **Connectivity.** The host and the clients meet through a rendezvous service and try UDP hole punching. When punching fails (a symmetric NAT), traffic goes through a relay. The rendezvous and relay services belong to the hosting product (`../genos`), not to this repository. The engine accepts a relay address and a session token (`--relay ADDR`, `--session-token T`).
- **Host migration.** Open. When the host leaves, the session ends today.

| | Dedicated | Peer-to-peer (listen server) |
|---|---|---|
| Authority | A machine no player controls | A player's machine |
| Cheating exposure | Clients see only interest; the server is trusted | The host sees all state and can change the simulation. Use it for co-operative and friendly play. Competitive play uses dedicated servers |
| Latency advantage | None | The host's own client has zero latency |
| Host upload | A data-centre link | (N - 1) × the per-client rate: 16 players at 43 KB/s is 5.5 Mbit/s; 32 players is 11 Mbit/s; 100 players is 34 to 88 Mbit/s, past most home links. The default player cap for a listen server is 32, and `snapshot_bytes` is lower |
| Host CPU | Server tick only | Server tick plus a full client frame. The server tick runs first on the job system in the same frame |

### Interest and relevancy

Interest follows the world cells of [ADR 0049](../../adr/0049-world-cells-and-shared-ref-counted-residency.md).

1. The server keeps, for each world cell, the list of replicated entities whose position is in that cell. An entity that moves to another cell moves to that list on the same tick.
2. A connection's **interest cells** are the cells whose bounds are within `interest_radius_m` of that connection's view body.
3. An entity in an interest cell is in interest when its class distance allows it. `NetClass` sets `cull_distance_m` per class (for example, a person at 500 m, a vehicle at 2 000 m, an aircraft at 4 000 m). An entity with `always_relevant` (game state, a team marker) is always in interest.
4. An entity that leaves interest stays for `relevancy_hold_ticks`. Then the server sends a despawn. This stops churn at the edge.
5. The priority of an in-interest entity is the accumulated priority since it was last sent, scaled by distance and by the view cone. The snapshot writes entities in priority order until `snapshot_bytes` is spent. Spawns and despawns are written even when the budget is spent.

The server's **residency** is the union of all interest cells plus `sim_radius_m` around each view body. The server loads `LoadProfile::Sim` data for those cells only. A client's residency is its own camera need ([world streaming](../world-streaming.md)) restricted to relevancy.

### Prediction and rollback

The client predicts only its owned view body, and later the vehicle it drives. Each client tick samples the action map once into an `InputFrame`. The client steps the owned body and stores the pose in a 128-tick ring.

When a snapshot for tick `T` arrives, the client compares the server's snapped pose with its own snapped prediction at `T`, bit for bit. On a mismatch it restores the server pose and replays `InputFrame`s `T+1 …` now, for that body only. Rhai does not run inside the replay. Other entities interpolate between the two snapshots that bracket `now - INTERP_TICKS`.

Hit tests for hitscan weapons run on the server against hit volumes rewound to the shooter's aim tick, at most `REWIND_TICKS` back ([weapons](../weapons.md) owns the weapon state).

### Determinism

Same-process determinism is required. Two worlds with the same spawns, the same content, and the same `InputFrame` sequence produce the same `replicated_checksum`. The server tick uses the job system's serial mode. Cross-platform bit identity of `f32` and `f64` simulation math is not required, because the client never simulates a remote body: it holds the server's snapped bits for every replicated position, rotation, and velocity.

### Headless server

`genos-server` opens no window, no Vulkan device, and no audio device. It loads `LoadProfile::Sim`: collision, navigation tiles, the terrain heightfield, and gameplay data. It streams those cells as interest moves. Its MCP listener is the same command catalogue, on its own port.

## What other systems give this plan

Each system record states five lines. This table is the short form for the systems the world plan touches.

| System | Replicated state | Authority | Prediction / rollback |
|---|---|---|---|
| Physics | Snapped pose (`NetPos`, rotation, velocity: lossless), sleep bit, vehicle block | Server | Owned body only |
| Scene ECS | `NetId`, root pose, parent `NetId`, prefab hash | Server | None (follows physics) |
| Assets | `AssetId` and subset hashes for interest | Server lists, client loads | None |
| World streaming | Nothing. Each peer computes its own residency. The server sends interest. | Server for interest, each peer for residency | None |
| Terrain | The terrain content hash. Runtime deformation (a crater notice) is in the format and the code paths, but it is not a tested or committed feature yet. | Server | None |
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
| Two peers disagree | `replicated_checksum` per tick on the server and each client, `position_bit_mismatches`, `net_dump` of one `NetId` on each |
| Lost input | `net_metrics.input_late`, `input_missing` |
| A notice is stuck | `net_metrics.notices_unacked`, oldest age |
| The server tick is over budget | `net_metrics.tick_ms` (p50, p99), `ticks_behind` |
| The link is bad | `rtt_ms`, `loss_pct`, `jitter_ms` per connection, `relayed` |
| Bandwidth grows | `bytes_per_record` (mean, p99), `full_form_records`, `baseline_age_snapshots`, `kbps_up`, `kbps_down` per connection |

`net_snapshot` writes the session state (server world, client rings, link seeds) as JSON. `net_restore` reads it back, so a desync reproduces.

## Settings

`NetSettings` implements `EngineSettings` ([settings principles](../../engine/settings-principles.md)). Keys: `snapshot_every`, `interp_ticks`, `snapshot_bytes`, `input_redundancy`, `interest_radius_m`, `sim_radius_m`, `relevancy_hold_ticks`, and, in debug builds, `link_latency_ms`, `link_jitter_ms`, `link_loss_pct`, `link_seed`, plus `max_players`, `max_relevant`, `relay`, and `session_token`. The MCP commands are `get_net_settings`, `set_net_settings`, `net_metrics`, `net_dump`, `net_snapshot`, and `net_restore`. Launch arguments: `--server`, `--listen` (host and play), `--connect ADDR`, `--port N`, `--interest-radius M`, `--relay ADDR`, `--session-token T`. `GENOS_NET_PORT` mirrors `--port` and applies only when the argument was omitted.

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
| N8 | Interest by world cell, class distance, hold | `an_entity_beyond_its_class_distance_is_not_sent` |
| N9 | Priority accumulator and byte budget | `a_full_budget_defers_far_records_first` |
| N10 | UDP edge, handshake, content hash | `a_manifest_mismatch_refuses_the_connection` |
| N11 | `genos-server` headless process | `the_server_runs_600_ticks_without_a_device` |
| N12 | `debug/networking` with the probes above | `genos-net-view --check` writes `./genos-debug/networking/metrics.json` |
| N13 | Server residency follows interest cells | `a_cell_no_connection_needs_unloads_after_the_hold` |
| N14 | Listen server: host and client in one process over an in-memory link | `a_listen_host_and_a_remote_client_hold_the_same_bits` |
| N15 | Relay address and session token at the UDP edge | `a_client_reaches_the_host_through_a_relay_in_memory` |

Networking runs in parallel with world plan phases W1 and W2. It does not gate them, and they do not gate N1 to N7, N9 to N12, N14, or N15. N8 and N13 wait for the world cell index (W2). The N3 codec uses `f64` positions once W1 lands; before that it snaps the `f32` positions the same way.

## Exit tests

- 128 clients, 10 000 replicated entities, links at 100 ms ± 20 ms and 2 % loss, 10 minutes: p99 prediction error ≤ 50 mm, no stuck notice, server tick p99 ≤ 10 ms on the owner's PC.
- Every client's copy of every replicated position in its interest equals the server's bits at the same tick (`position_bit_mismatches == 0`).
- A client that walks from one corner of the 16 km map to the other sees no entity pop inside its class distance (`interest_enter` happens outside 90 % of that distance).
- Per-connection send rate ≤ (`snapshot_bytes` + overhead) × 30 bytes/s: 112 KB/s with the default 3 600 bytes. The spread-out case measures ≤ 50 KB/s.
- A listen server with 16 remote clients keeps its own frame under its preset budget and sends ≤ 6 Mbit/s.

## Open decisions

These are not decided here.

1. The replay file format and the killcam (PR #14 D1 to D19).
2. Live edit, save-back, and the agent tool over a live session (PR #14 D20 to D37).
3. Lockdown, grants, mods, and session modes (PR #14 D38 to D54).
4. Encryption and authentication of the datagram.
5. Client prediction of a driven vehicle (physics plan: after the owned-body test is green).
6. Host migration for a peer-to-peer session.
7. Removal of "Gameplay networking waits" from `docs/architecture.md` and the rubric. That happens when Anthony accepts this plan.

## References

- Timothy Ford, "Overwatch Gameplay Architecture and Netcode", GDC 2017.
- Yahn Bernier, "Latency Compensating Methods in Client/Server In-game Protocol Design and Optimization", Valve, 2001.
- Quake 3 Arena snapshot delta (id Software, 1999), as described by Fabien Sanglard, "Quake 3 Source Code Review: Network Model".
- Glenn Fiedler, "Networked Physics" and "Snapshot Compression", gafferongames.com, 2014–2015.
- Unreal Engine, "Replication Graph" and "Iris" documentation (interest by spatial grid and per-class cull distance).
- Photon Fusion documentation (server state authority, moving input authority).
- GGPO (Tony Cannon): restore and replay, applied here to one owned body.
- [Physics plan](../physics/plan.md), [asset plan](../assets/plan.md), [Scene ECS](../ecs-scene.md), [world plan](../world/plan.md).
