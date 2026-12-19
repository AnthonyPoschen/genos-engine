# debug/networking

`genos-net-view`, the networking debug binary. It runs one server and N clients in one process, joined by seeded lossy links. It runs **headless with stats only**: no window and no draw. An agent drives it over the CLI or MCP. The record is [docs/systems/networking.md](../../docs/systems/networking.md).

```
cargo run --release -p genos-net-view -- --list                      # case picker
cargo run --release -p genos-net-view -- --check                     # every case, gates, ./genos-debug/networking/metrics.json
cargo run --release -p genos-net-view -- --case battle --seconds 20  # one case, metrics JSON
cargo run --release -p genos-net-view -- --case battle --snapshot-bytes 1500
cargo run --release -p genos-net-view -- --case spread --replay      # run twice, compare checksums
cargo run --release -p genos-net-view -- --case duel --snapshot s.json --dump 0
cargo run --release -p genos-net-view -- --restore s.json            # rebuild, compare every checksum
cargo run --release -p genos-net-view -- --case duel --loss-pct 10 --knockout replay   # must fail
cargo run --release -p genos-net-view -- --mcp                       # MCP on 127.0.0.1:8768
```

## Live server check

Run `cargo run --release -p genos-net-view --example town -- --ticks 600`
to check 256 players and 512 scripted movers in one region. See the
[game server](../../docs/systems/game-server.md) for the measured work,
UDP startup, listen mode and replay checks.

## Cases

| Name | What it shows |
|---|---|
| `duel` | 2 clients and 4 moving bodies: a quick look. |
| `spread` | The plan's spread-out case: 16 players and 40 moving objects (plus 200 still). Gate: ≤ 50 KB/s per client. |
| `battle` | The plan's battle: 100 players and 100 moving objects, `snapshot_bytes` 3 600. Gate: ≤ 112 KB/s per client. |
| `battle_nocap` | The battle with no byte cap. |
| `battle_full` | The battle with no delta: every body in the full form each snapshot. |

Every case uses links at 100 ms ± 20 ms and 2 % loss, and puts the bodies 3 km to 5 km from the origin. Every case gates `position_bit_mismatches == 0`, `replicated_checksum_mismatches == 0`, `prediction_error_mm_p99 <= 50`, every owned body on the server's bits, and no notice older than 1 s.

## Guided review

Read `kb_s_down_max` against the plan's bandwidth table. Read `prediction_error_mm_p99` and `rollbacks` against `input_missing` and `input_late`. A rollback with no missing or late input is a determinism fault. Read `records_deferred` under a byte cap and `interp_held_pct` (a remote body drawn past its newest snapshot). Then knock out the replay and see the check fail.

## MCP commands

`net_cases`, `net_load` (`case`, `clients`), `net_reset`, `net_step` (`ticks`), `net_metrics`, `net_dump` (`index`), `get_net_settings`, `set_net_settings` (rebuilds the session at tick 0), `net_snapshot`, `net_restore` (`snapshot`), `net_quit`.

## Scaffolding not here

There is no picture, so there are no screenshots, no sliders on a panel, and no scene files from `debug/scenes/`. The cases are the presets. `net_reset` is the reset. `--replay` and `net_restore` are the replay. The view mode `interest` arrives with N8.
