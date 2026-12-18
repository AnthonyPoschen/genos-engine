# Networking

The [game server](game-server.md) runs an authoritative physics world, headless or with a local player. It exchanges movement and scoped application events over UDP and writes a world replay. The [core-networking plan](core-networking/plan.md) also describes future work. The original seeded session remains the reference for prediction and link experiments.

## Goal

One server is the only writer of replicated state. Clients predict their owned body and interpolate every other body. Each client holds the server's position bits exactly (`position_bit_mismatches == 0`).

## What is built

| Piece | Where | Plan step |
|---|---|---|
| `NetSettings`, `NetId`, `InputFrame`, the constants | `crates/net/src/{settings,ids,lib}.rs` | N1 |
| `TickClock`: whole 1/60 s ticks from real frame `dt`, exact remainder, a per-frame cap, `ticks_behind` | `crates/net/src/tick.rs` | N2 |
| `NetPos` (2⁻¹⁶ m, `i64`), `NetVel` (2⁻¹⁶ m/s), `QuatQ` (smallest three), `NetBody` (a `genos-ecs` component) | `crates/net/src/netpos.rs` | N3 |
| Bit packer, zigzag deltas with a 5-bit length | `crates/net/src/bits.rs` | N3 |
| Snapshot codec: delta against the acknowledged baseline, change mask, full form, despawn, the ECS write tick as the dirty bit, byte budget by priority | `crates/net/src/snapshot.rs` | N3, N9 (budget only) |
| Seeded lossy link in memory (latency, jitter, loss, forced drops); UDP edge on `std::net::UdpSocket` | `crates/net/src/link.rs` | N4, N10 |
| Datagram header, acks, reliable ordered notices, RTT | `crates/net/src/channel.rs` | N5 |
| Owned-body step (kinematic stand-in), prediction ring, restore and replay | `crates/net/src/{body,predict}.rs` | N6 |
| Interpolation at `now - interp_ticks` | `crates/net/src/interp.rs` | N7 |
| One server and N clients in one process, virtual time | `crates/net/src/session.rs` | N12 harness |
| Debug binary `genos-net-view` | `debug/networking/` | N12 |
| Live peers, per-connection interest and event routing | `crates/net/src/server.rs` and `server/` | N8–N10, N14 |
| Headless binary and streaming world replay | `crates/net/src/bin/genos-server.rs`, `crates/net/src/replay.rs` | N11 |

The [live server](game-server.md) implements cell-based interest, age priority, UDP admission with a manifest check, a headless host and a local client. Asset residency, class distances, relay service and a server MCP endpoint remain open. A game supplies the manifest and simulation content.

## Snapshot delivery after the simulation step

The server applies inputs and changes the world in serial order as required
by [ADR 0031](../adr/0031-job-system.md). After that step, it sorts the
bodies once. The encoder in `crates/net/src/session/delivery.rs` borrows
that immutable slice for every connection. No worker accesses the ECS.

The caller processes the first batch. Scoped threads process disjoint
connection slices. Each batch reuses one candidate buffer. Each connection
owns its priority counters, acknowledged baseline, history and channel.
The caller collects packets and statistics in connection order before
the next step. A worker error fails the tick. Discard the failed session.

The session chooses the smaller of available parallelism and one thread
per 16 connections, with a minimum of one. Below 32 connections the
caller does all the work. The threads last one snapshot pass. Thread
startup, slow workers and CPU contention count toward tick time.
The test `uneven_batches_preserve_every_connections_datagrams` compares
the bytes from 1 and 4 threads under loss and a tight byte budget.

The seeded harness scans all bodies. The live server shares a spatial index
and prunes old views when a client acknowledges a newer baseline.

## The seeded session wire format

- **Datagram header, 12 bytes:** protocol version `u16`, connection `u16`, packet sequence `u16`, acknowledged sequence `u16`, and an ack bit field `u32` for the 32 packets before it. Sequence 0 is not sent. An acknowledged sequence of 0 means "nothing received yet". Then a notice block (count `u8`; each notice is id `u16`, length `u16`, bytes) and one payload block.
- **Snapshot part block, 9 bytes plus data:** kind, tick `u32`, part, part count, length `u16`. A snapshot larger than one datagram is split. A lost part drops that snapshot. The next snapshot is a delta against the newest one the client acknowledged.
- **Input block, 10 bytes plus 9 per frame:** kind, the newest snapshot the client decoded (`u32`, the snapshot acknowledgement), the newest input tick `u32`, a count, and the frames newest first. The default is 4 frames, sent every 2 ticks, so each tick is in two packets.
- **Snapshot payload, bits:** tick, baseline bit and tick, record count, then records in `NetId` order. A record is the index step, a 2-bit op, and the body. An update writes a 4-bit change mask and per-axis deltas (1 bit for an axis that did not change). A full record is 32 + 112 + 50 + 96 + 32 bits. A despawn writes the generation.

## Measurements

`genos-net-view --check`, 11 Dec 2026, this machine (a shared PC, not the owner's), links 100 ms ± 20 ms and 2 % loss, 2 s warm-up, 10 s measured. Bandwidth is the wire: payload, the 22 bytes of header and block per datagram, and 28 bytes of IPv4 and UDP. The bodies are 3 km to 5 km from the origin.

| Case | Records per snapshot | Bytes per snapshot | Per client, down | Plan model, down |
|---|---|---|---|---|
| `spread`: 16 clients, 40 moving, 200 still | 51 | 807 | 24.2 KB/s | 43 KB/s |
| `battle`: 100 clients, 100 moving, 200 still, `snapshot_bytes` 3 600 | 176 | 2 516 | 75.5 KB/s | 112 KB/s |
| `battle_nocap` | 179 | 2 563 | 76.9 KB/s | 151 KB/s |
| `battle_full`: no delta (full form, still bit-packed), all 400 bodies | 400 | 17 260 | 518 KB/s | 373 KB/s (200 records, no bit packing) |
| `battle --snapshot-bytes 1500` | 90 | 1 467 | 44.0 KB/s | — |

- A moving record is 13.5 to 14.7 bytes (mean), 18.8 bytes (p99). The model is 24 bytes. A full record is 41.3 bytes. The model is 40 bytes.
- Up: 2.56 KB/s per client. The model is 2.8 KB/s.
- Server upload for 100 battle clients: 60 Mbit/s. For 128 clients at the same rate: 77 Mbit/s.
- `prediction_error_mm` p99: 0 mm. `rollbacks` in the window: 0. `position_bit_mismatches`: 0. `replicated_checksum` mismatches: 0. Every owned body holds the server's bits.
- The baseline is 7 snapshots (233 ms) old on average, because the acknowledgement takes one round trip (216 to 224 ms measured, with up to 2 ticks of ack delay). The plan's record model assumed a 100 ms baseline.
- Server tick p99 (simulation and encode for every connection, one thread): 1.1 ms for `spread`, 10.2 ms for `battle`. This machine runs other jobs, so these times are not a measurement of the budget. The owner's PC runs the same command.

## Probes

The probes are on `genos-net-view` (CLI and MCP). `net_metrics` replies with all of them for the window since the last call.

| Failure mode | Probe |
|---|---|
| The owned body corrects often | `prediction_error_mm_p50`, `prediction_error_mm_p99`, `rollbacks`, `replayed_ticks`, `owned_converged` |
| A snapshot overflows its budget | `bytes_per_snapshot_mean`, `bytes_per_snapshot_p99`, `records_deferred` |
| Two peers disagree | `position_bit_mismatches`, `replicated_checksum_mismatches`, `replicated_checksum`, `net_dump` |
| Lost input | `input_missing`, `input_late` |
| A notice is stuck | `notices_unacked`, `notice_oldest_ms` |
| Threads including the caller on the last snapshot pass | `encode_threads` (0 before delivery) |
| The server tick is over budget | `tick_ms_p50`, `tick_ms_p99`, `ticks_behind` |
| The link is bad | `rtt_ms`, `jitter_ms`, `loss_pct`, `relayed` (always false), `snapshots_dropped` |
| Bandwidth grows | `bytes_per_record_mean`, `bytes_per_record_p99`, `full_form_records`, `baseline_age_snapshots`, `kb_s_down_mean`, `kb_s_down_max`, `kb_s_up_mean`, `server_up_mbit_s` |
| A remote body is drawn past its data | `interp_held_pct`, `render_delay_ticks` |

`net_snapshot` writes the run (case, settings, seed, tick), the server bodies, and the checksum of every peer. `net_restore` rebuilds that run, runs it to the same tick, and compares every checksum. The session is deterministic, so this reproduces a desync. The harness has no graphical interest view.

## Settings

`NetSettings` is on `Scene.net` and implements `EngineSettings` (`crates/scene/src/settings.rs`). `get_net_settings` and `set_net_settings` are on the MCP catalogue. The Perf page of the debug menu has a Net fold with sliders for `snapshot_every`, `interp_ticks`, `snapshot_bytes`, `input_redundancy`, `link_latency_ms`, `link_jitter_ms`, and `link_loss_pct`. The session file keeps the value. `genos-net-view` takes every key with `--set KEY=VALUE` and has its own `get_net_settings` and `set_net_settings` for its session. The standalone server takes `--bind IP:PORT` and has no port environment mirror.

Keys: `snapshot_every` (2), `interp_ticks` (6), `snapshot_bytes` (3 600; 0 removes the cap), `input_redundancy` (4), `delta` (on), `interest_radius_m`, `sim_radius_m`, `relevancy_hold_ticks`, `link_latency_ms`, `link_jitter_ms`, `link_loss_pct`, `link_seed`, `max_players` (128), `max_relevant` (1 024), `relay`, `session_token`. The interest, residency, relay, and player-cap keys are stored and parsed. No code reads them yet.

## Tests

`crates/net/tests/net.rs`: `net_settings_round_trip` (N1), `ten_frames_of_25_ms_run_15_ticks` (N2), `a_delta_against_the_baseline_restores_the_world` (N3), `the_same_seed_drops_the_same_packets` (N4), `a_notice_arrives_once_under_20_percent_loss` and `one_lost_packet_loses_no_input` (N5), `owned_body_reconciles_after_a_dropped_input` (N6), `a_remote_body_is_drawn_at_now_minus_6_ticks` (N7), `every_client_holds_the_server_bits_under_loss` (exit test bits), `a_full_budget_defers_far_records_first` (N9 budget), `a_datagram_crosses_a_loopback_socket` (UDP edge). `debug/networking`: `a_snapshot_restores_to_the_same_bits`, `the_duel_passes_and_a_knocked_out_replay_fails`. Unit tests in `bits.rs` and `netpos.rs`.

Each test fails without its feature. These were checked by hand: no replay fails N6, no delta fails N3, redundancy 1 fails `one_lost_packet_loses_no_input`, a lost first packet that counted as acknowledged fails N5. `--knockout replay` fails `--check`.

## Departures from the plan

1. **Owned-body step.** The plan names the physics character for prediction. `genos-net` uses a kinematic walk step (`body.rs`) with the same contract: it reads snapped values and snaps its result. The physics body replaces it when the physics plan's owned-body step lands.
2. **Snapshot acknowledgement.** The client names the newest snapshot it decoded in each input block (as Quake 3 does). The packet ack bits drive notices and RTT. The plan says "the newest snapshot the client acknowledged" and does not fix the mechanism.
3. **Header.** The header is 12 bytes, and a datagram carries 22 bytes of header and block. The plan's model uses 16 bytes.
4. **Baseline memory.** The server keeps, per connection, the view it sent for each of the last 32 snapshots. That is simple and exact under the byte budget, but it costs 32 × entities × 56 bytes per connection. The plan's model is one shared entity history plus 64 KB per connection. The live server shares the current world, with separate acknowledged baselines for different views.
5. **No delta case.** `battle_full` writes every body in the full form, still bit-packed, and includes the still bodies. The plan's row has 200 records and no bit packing.
6. **Priority.** Priority is `age in ticks / (50 + distance in meters)`. The live server measures age against the acknowledged view. The seeded session measures time since transmission. Neither uses a view cone.

## The five lines

- Replicated state: the datagram header, acks, snapshots of `NetBody` (`NetPos`, `QuatQ`, `NetVel`, 32 state bits), input frames, scoped events and retained configuration.
- Authority: the server, for all replicated state. A client sends input frames and opaque game requests.
- Prediction / rollback: the seeded session restores the owned body and replays input frames. The live client exposes verified views for game prediction.
- Determinism: same-process, checked by `replicated_checksum`. Quantized values cross machines, so a client never simulates a remote body.
- Headless server: `genos-net` opens no window, no device, and no socket unless the UDP edge is used. `genos-server` runs the same fixed physics step in both modes.
