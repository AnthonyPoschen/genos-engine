# debug/scopes

`genos-scopes`, the scopes debug binary. It is headless and needs no GPU: it reads a weapon's optic data (`.weapon` `optics`) and the `sight_line` socket of every optic option of every sight, and runs the optics gates. The picture gates (the chart through the ACOG, the reflex dot on its target, the ADS entry, the lens cost) are `crates/render/tests/scope_picture.rs`. The record is `docs/systems/scopes.md`.

```
cargo run --release -p genos-scopes-debug -- --gates --calibrate
cargo run --release -p genos-scopes-debug -- --weapon assets/weapons/m4_rifle.weapon --gates
```

## Arguments

| Argument | Meaning |
|---|---|
| `--weapon FILE` | The `.weapon` document; default `assets/weapons/m4_rifle.weapon`. |
| `--gates` | Run every gate on every optic option of every sight. One line each; exit 1 on a failure. The default. |
| `--calibrate` | Break each gate on purpose and check that it fails (`CAUGHT`). Exit 1 when one is `MISSED`. |
| `--root DIR` | Where asset paths start; default the current folder. |
| `--out DIR` | Where `scopes_report.txt` goes; default `./genos-debug/scopes`. |

No environment variable mirrors these arguments.

## Gates

| Gate | Passes when | Calibration (must fail) |
|---|---|---|
| `no_pip` | the lens is push constants only (144 bytes); the GPU test asserts no image and no device memory | (the GPU test) |
| `<sight>/<option> zero` | the reticle the lens draws (eye on the axis) is within 0.1 MOA of the bore's point at the optic's `zero_m` | the reticle aims along the sight line |
| `<sight>/<option> magnification` | the camera zoom is the optic's magnification and the lens upscales nothing (residual 1) | no camera zoom |
| `<sight>/<option> exit_pupil` | the image is full on the axis, dark with the eye 6.5 mm off, a tunnel with the eye 45 mm too far | (the GPU pictures) |
| `<sight>/<option> parallax` | a reflex dot is within 1 MOA of the target at its parallax-free distance for any eye in the window (5 x 5 grid); the line also gives the parallax at 200 m | the dot is a point on the glass |
| `<sight>/<option> data` | every option of a sight's slot has optic data, or is iron sights | the ACOG's data dropped |

## Picture gates (GPU, headless Weston + lavapipe)

    WAYLAND_DISPLAY=<private headless Weston socket> VK_DRIVER_FILES=<lavapipe ICD> \
      cargo test -p genos-render --test scope_picture -- --test-threads=1 --nocapture

The graded frames are written as PPM to `target/tmp/scope_picture/`. The knockouts are in `scripts/ci-gate-knockout.sh` (`scope_true_zoom`, `reticle_at_infinity`).

## Captures

`genos-editor --headless --viewer-gpu --drive '{"do":"open_file","path":"assets/meshes/m4_rifle.json"}' --drive '{"do":"viewer_view","ads":{"sight":"primary","chart":100}}'` draws the aim through the ACOG; `--scope enabled=off` draws the solid optic (the picture before the lens). The editor prints one `ads ...` line with the resolved eye, lens and reticle.
