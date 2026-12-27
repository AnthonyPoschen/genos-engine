# AGENTS.md

Genos Engine is the runtime and the Linux editor. The hosting service is `../genos`. Keep those products apart.

## Rubric

Every coding agent and every planning agent follows `docs/agent-rubric.md`. A reviewer scores the change on that checklist. The pull request includes the self-scored table (`pass`, `fail`, or `n/a`, with evidence). The first scored item is a dedicated debug binary for every engine system, under `debug/<system>/`. The second is observability: every failure mode and every tunable has a probe. Lighting is the reference for both. The inventory is `docs/systems/lighting/debug-standard.md`.

## Design principles

Before you add a feature, an editor surface, an MCP command, an asset path, a scene format, or tooling an agent will use, read `.cursor/skills/design-principles/SKILL.md`. Those principles are how an agent observes a system, reasons about it, and makes a precise edit. Lighting's MCP and debug surface is the worked example.

## Agent skills

Every agent session that uses the engine's MCP tools or asset tools (live, scripted test, or cloud agent) loads `skills/genos-engine/SKILL.md` first. It is the entry point and routes to the other skills: `mesh-editing` before any mesh edit, `humanoid` for a humanoid, `hard-surface-weapons` for a weapon, `pbr-materials` for materials. Before an agent reports any art stage as done (a body, clothing, kit, rig, weapon, material or bake), it runs every step in `skills/mesh-critique/GATES.md`. It ends with `skills/session-retro/SKILL.md`. The skills are written for anyone who installs the plugin in a game project; rules that apply only to engine work stay in this file. The folder installs as a Claude Code or Cursor plugin (`skills/README.md`).

## Improve the next run

As you work, look for steps that waste calls, miss visible faults or rely on stale instructions. When you verify a better approach, update the owning skill or system record in the same change. Prefer a regression test or a probe for a repeatable failure. Include the failing example, the command that now catches it and what the result can establish. Keep one source of truth and link to it. Put a lesson here only when it applies across the repository.

## Domain

This repository has one context. Before you add a term or a decision, read `docs/agents/domain.md`.

## Architecture

Before you add a crate, a platform path, a window, or a renderer, read `docs/architecture.md`.

Before you change the language, the repository split, the input model, the window, or the graphics API, read `docs/adr/`.

## Native calls

Before you add a dependency, read `docs/adr/0007-native-calls-go-to-the-system-and-vulkan.md`. This covers the window, the input, the graphics, the audio, and the network.

## Scripting

Before you add a script, a mod API, or the `rhai` crate, read `docs/adr/0009-rhai-is-the-scripting-language.md`.

## Lighting

Before you add lights, shadows, or global illumination, read `docs/systems/lighting/README.md` and `docs/adr/0012-gi.md`. GI v1 (radiance cascades) was removed; do not bring it back.

## Breaking Point

Before you write vector math, quaternion math, a camera, or a view-projection, read `docs/references/breaking-point.md`.

## Rust

Finish a Rust change only after `cargo build --workspace` and the tests for the crates you touched pass. The workspace denies compiler warnings. A new crate sets `[lints] workspace = true`. `InputCode` keeps the input-zig names, so that enum is the one allowed `non_camel_case_types` exception.

## Assets

Art assets live under `assets/` and are tracked with Git LFS. Read `docs/engine/assets.md` before adding an asset, a texture, or a mesh. `assets/source/<name>/` holds the untouched originals and a credits file. `assets/built/<name>/` holds the engine-ready files when conversion is not cheap enough to repeat on every build.

CI and cloud agents clone with `GIT_LFS_SKIP_SMUDGE=1` and do not `git lfs pull` those trees unless the task draws the textured scenes. A normal push still uploads the objects.

## Tools

A new tool signals intent with command-line arguments. An environment variable is only a secondary mirror of an argument: the argument wins when both are set, and the variable applies only when the argument was omitted. Document every argument in `--help` and in the system record.

The lighting debug binary (`debug/lighting`) writes screenshots, dumps, and logs under `./genos-debug/<kind>/` in the current working directory. `--out <dir>` changes that directory. It does not write those files under `$HOME`.

## Lint before push

Run `scripts/install-git-hooks.sh` once per clone. It installs a pre-push hook that runs `scripts/lint.sh` and leaves unrelated hook commands in place. Cloud bootstrap (`.cursor/install.sh`) runs the installer. A local hook is not enforcement: `git push --no-verify` skips it, and a clone does not have the hook until the installer runs. CI remains the authority. File size and the compose SPIR-V ceiling are `scripts/max-file-size.sh`, documented in `docs/LINT_RULES.md`. Raising a recorded ceiling needs the label `baseline-growth-approved`, an owner line, and a commit that touches only baseline files.

## Lighting terminology

`docs/lighting/GLOSSARY.md` is authoritative for lighting names. Code, settings keys, CLI flags, env mirrors, MCP names, debug-menu labels and docs use only its terms. A new concept gets an entry (a one- or two-line definition, its Role, its literature equivalents and a More-detail link) in the same PR that introduces it. If a change makes something behave differently from what its name says, rename it in that PR (or open a rename issue) and update the glossary. Public names (config keys, CLI flags, env vars, MCP tools) keep the old name as a deprecated alias that logs a warning for at least one release. Historical terms stay in the glossary's Historical section and are not reused. When evaluating an external technique, map it with the glossary's "How to compare a new technique" table. Pending renames are listed in `docs/lighting/RENAMES.md`.

## Input behavior

`../input-zig` is the behavior source for the input port. Preserve the tested platform calls. The file list is in `docs/architecture.md`.

## Settings

Every engine-feature setting follows `docs/engine/settings-principles.md`. It is a public serializable value any system can read and write, it is on the MCP command catalogue, and a person can edit it from the debug menu or UI. Lighting is the reference. A game may map its own player settings onto that value, or show the raw value.

## Arguments

A tool signals intent with command-line arguments. An environment variable is only a secondary mirror of an argument: the argument wins when both are set, and the variable applies only when the argument was omitted. Document every argument in `--help` and in the system record.

## Output

An output-writing command behaves as a Unix tool. It writes into the current working directory by default, under `./genos-debug/<kind>/`. It takes `--out <dir>`, and that argument overrides the default. It does not write under `$HOME` unless that path was passed in. An environment variable is a mirror of the same engine setting, not a second location. The directory is an `EngineSettings` value, on the MCP catalogue, and in the debug menu, as in `docs/engine/settings-principles.md`. Count, size, and age caps stay on that directory.

## Systems

Before you change a system, rewrite a system, or add a game feature that uses one, read `docs/systems/README.md` and the matching system file. When the goal, the intent, the game use, or a limit changes, edit that system file in the same change.

Every new system is designed with networking in mind. Before writing that system's plan, read `docs/systems/core-networking/plan.md` and the networking row in `docs/agent-rubric.md`. The plan states replicated state, authority, prediction or rollback, determinism, and headless server behavior. The implementing commit copies those five lines into the system record.


## Cursor Cloud

Cloud agents bootstrap with `.cursor/install.sh` (see `.cursor/environment.json`). That script installs the Wayland and Vulkan build deps, Mesa lavapipe, headless Weston, and a current stable Rust toolchain, then builds the workspace.

There is no GPU on the cloud image. Vulkan is lavapipe (`VK_ICD_FILENAMES` / `VK_DRIVER_FILES` → `/usr/share/vulkan/icd.d/lvp_icd.json`). Picture and window tests need a Wayland compositor: use `tools/lighting/headless.sh` when that script is present (starts Weston `--backend=headless` and runs the given command), or start Weston the same way yourself with a private `XDG_RUNTIME_DIR`.

`cargo test --workspace` on lavapipe: skip `the_first_click_locks_the_pointer_and_escape_releases_it` (needs Hyprland). These GPU picture checks disagree with lavapipe and are expected fails here: `a_camera_spin_does_not_recolor_the_wall`, `the_outside_lamp_and_the_fire_stop_at_the_corridor_wall`, and `walking_does_not_flip_the_light_between_states` in `crates/render/tests/gpu_frame.rs`, and both tests in `examples/stress/tests/picture.rs`. Timing on lavapipe means nothing; use it for correctness only.

A new lighting or render picture gate uses the presented-frame helper in `crates/render/tests/gate_presented.rs` (it must read the presented image or a counter from it) and is added to `scripts/ci-gate-knockout.sh`. That script must stay green: the gate passes with its production guard on, and goes red when `GENOS_KNOCKOUT` removes that guard. Named guards live in `crates/render/src/gate.rs`.

Vulkan validation: `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --` runs (genos-camera for 60 frames, then the gpu_frame suite) on lavapipe with `VK_LAYER_KHRONOS_validation`; any validation error fails it. CI runs it as the `vk-validation` job; run it locally before pushing a render change. The gate fails when it cannot find the Khronos validation layer, because a run without the layer reports nothing; on a machine without a system install, point `VK_ADD_LAYER_PATH` at a layer's `explicit_layer.d`. Only device-limit VUIDs that cannot fire on the minimum spec go in `lint/vk-device-limits.txt`; API misuse is fixed, never listed.

`make verify` runs `examples/stress/scripts/smoke.rhai`. On lavapipe, `wait_settled` can hit its frame cap while the script checks still pass.

## Proof

Before you implement the first scene, read `docs/goals/mvp-scene.md`.
