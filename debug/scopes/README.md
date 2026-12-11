# debug/scopes

`genos-scopes`, the scopes debug binary. Its gates are headless and need no GPU: it reads a weapon's optic data (`.weapon` `optics`) and the `sight_line` socket of every optic option of every sight, and runs the optics gates. `--picture` runs the lens probes on a GPU (a Wayland display and Vulkan): the magnification in and outside the lens, the sharpness steady and turning, the scope shadow against the model, the lens cost. The picture gates are `crates/render/tests/scope_picture.rs`; both draw the scenes of `crates/render/tests/scope_fixture/`. The record is `docs/systems/scopes.md` (ADR 0052).

```
cargo run --release -p genos-scopes-debug -- --gates --calibrate
cargo run --release -p genos-scopes-debug -- --weapon assets/weapons/m4_rifle.weapon --gates
WAYLAND_DISPLAY=<private headless Weston socket> VK_DRIVER_FILES=<lavapipe ICD> \
  cargo run --release -p genos-scopes-debug -- --picture --out genos-debug/scopes
```

A "before" picture of the old camera zoom (ADR 0051): build with `--features genos-render/knockout` and set `GENOS_KNOCKOUT=scope_screen_lens`.

## Arguments

| Argument | Meaning |
|---|---|
| `--weapon FILE` | The `.weapon` document; default `assets/weapons/m4_rifle.weapon`. |
| `--gates` | Run every gate on every optic option of every sight. One line each; exit 1 on a failure. The default. |
| `--calibrate` | Break each gate on purpose and check that it fails (`CAUGHT`). Exit 1 when one is `MISSED`. |
| `--picture` | The lens probes on a GPU; one `PROBE` line each; the frames as PPM in `--out`. |
| `--root DIR` | Where asset paths start; default the current folder. |
| `--out DIR` | Where `scopes_report.txt` and the probe frames go; default `./genos-debug/scopes`. |

No environment variable mirrors these arguments.

## Gates

| Gate | Passes when | Calibration (must fail) |
|---|---|---|
| `no_pip` | the lens is push constants (144 bytes) and one history buffer; the GPU test asserts no image | (the GPU test, knockout `scope_one_view`) |
| `<sight>/<option> zero` | the reticle the lens draws (eye on the axis) is within 0.1 MOA of the bore's point at the optic's `zero_m` | the reticle aims along the sight line |
| `<sight>/<option> magnification` | the frame stays at 1x (camera zoom 1) and the lens magnifies by the optic's magnification | the whole camera zooms |
| `<sight>/<option> parallax_probe` | a table of the reticle's parallax (true MOA) for an eye 1, 2 and 4 mm off at 50, 100 and 300 m; 0 at `parallax_free_m` | (a probe) |
| `<sight>/<option> exit_pupil` | the image is full on the axis, dark with the eye 6.5 mm off, a tunnel with the eye 45 mm too far | (the GPU pictures) |
| `<sight>/<option> parallax` | a reflex dot is within 1 MOA of the target at its parallax-free distance for any eye in the window (5 x 5 grid); the line also gives the parallax at 200 m | the dot is a point on the glass |
| `<sight>/<option> data` | every option of a sight's slot has optic data, or is iron sights | the ACOG's data dropped |

## Picture gates (GPU, headless Weston + lavapipe)

    WAYLAND_DISPLAY=<private headless Weston socket> VK_DRIVER_FILES=<lavapipe ICD> \
      cargo test -p genos-render --test scope_picture -- --test-threads=1 --nocapture

The graded frames are written as PPM to `target/tmp/scope_picture/`. The knockouts are in `scripts/ci-gate-knockout.sh` (`scope_screen_lens`, `scope_exit_pupil`, `reticle_at_infinity`, `scope_lens_accumulates`, `scope_one_view`).

## Captures

`genos-editor --headless --viewer-gpu --drive '{"do":"open_file","path":"assets/meshes/m4_rifle.json"}' --drive '{"do":"viewer_view","ads":{"sight":"primary","chart":100}}'` draws the aim through the ACOG; `--scope enabled=off` draws the solid optic (the picture before the lens). The editor prints one `ads ...` line with the resolved eye, lens and reticle.
