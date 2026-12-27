# Soldier animation tools

Run from the repository root. Use `--help` on any subcommand for defaults
and units. Mesh and sheet commands require
`cargo build --release -p genos-meshkernel --example mesh_do`.
Sheets use ImageMagick 7 (`magick`) and the system sans font.

```sh
anim() { cargo run -q --release -p genos-character-animation -- "$@"; }
anim locomotion --walks-only --out target/walk
anim check-locomotion target/walk/*.clips --out genos-debug/animation/walk.json
anim actions --check
anim limit-probe --resplit
```

## Authoring order

`tools/character/soldier_skel2/regen.sh` merges the installed humanoid sets,
regenerates locomotion, solves the upper body for each outfit and splits
the virtual joints back onto the skeleton. **It modifies assets/anims
even without --write.** Use a disposable checkout for experiments.
`--write` also installs the upper body, actions and animator. Inspect each
log under `--out DIR` for failures. Supply the bound body with
`--skin BOUND.gmesh`.

- `clipsets merge|split [FILES...]` updates the selected clip sets in place.
  `--skeleton PATH` selects the share rules and joint limits. The default
  files are the installed humanoid sets.
- `locomotion` builds both full sets. `--walks-only` or `--crouch-only`
  replaces only the corresponding walks. Pick a rig with `--skeleton`.
  `--out DIR` keeps results separate. `--write` updates installed clips.
- `animator --clips DIR --out PATH` sets directional speeds from the clips.
  `scene-fixtures SOURCE FIXTURE [PRODUCTION]` stages the sets and animator
  for `soldier_a1/scene_tests.sh`.
- `carry` fits low ready. Set `--pitch`, `--yaw`, `--drop`, `--rifle`,
  `--weapon-socket x,y,z,rx,ry,rz`, `--skeleton`, `--out` or `--write`.
  `place-rifle RIFLE OUT` uses the same socket override and accepts
  `--attachment SLOT` to place the slot's default option.
- `upper` fits and checks the rifle and pistol. Pick `--wear body|coat|carrier`,
  `--rifle`, `--pistol`, `--body`, `--skin`, `--mesh-do`, `--skeleton`
  and `--out DIR`. `--write` installs the selected sets. Use
  `--fit-pistol-grip` or `--fit-pistol-support` to report a fitted turn.
  `--debug[=true|false]` overrides `A3_DEBUG` and prints arm positions.
  A missing bound mesh skips the shoulder check. The bounded solver uses
  finite differences, refines free joints at stops and fits the shoulder
  against the physical pad edge. Expect small changes in solved keys.
  Use the printed gate measurements to evaluate a new solve.
- `actions` reads weapon sockets (`--rifle`, `--pistol`, `--ak`) and
  mechanisms (`--rifle-weapon`, `--pistol-weapon`, `--ak-weapon`).
  Select `--wear body|coat|carrier|all`, `--skeleton` and `--out DIR`.
  `--write` updates the installed clips. `--check` rebuilds the reload
  from the installed aim, including the split neck curve, and compares
  rotations by bone and time. Comparing by track order previously
  produced a spurious 180° difference after a split.
- `link-dressed MESH_DO DOC OUT` writes animator and socket commands.

## Probes

- `check-locomotion [CLIPS...]` accepts `--skeleton`, `--out FILE`,
  `--calibrate` for faulty cycles and `--fingers` for fingertip travel.
  `check-gloves [CLIPS...] --only NAME... --samples N` checks dressed
  intersections.
- `limit-probe [FILES...] --slack DEGREES` measures joint limits.
  `--resplit` evaluates the converted keys. `twist-probe BAKED` takes
  `--clips` and `--skeleton` to inspect baked torso twist.
- `steep-probe` and `grid-rows` take `--wear`, `--rows aim_d,aim_u`,
  `--skin` and `--out DIR`. The probe accepts repeated `--set NAME=VALUE`
  overrides from [tuning.json](src/upper/tuning.json) and `--no-skin`.
  The row builder requires wear and rows and can install with `--write`.
- `look-clips SRC OUT` uses `--clip` and `--time` for its reference pose.

## Review sheets

All rendering commands accept `--mesh-do PATH`. Use a fresh `--work DIR`
when the soldier or weapon changes because the armed copies are cached.

- `render-sheets [CLIPS...]` and `render-views --clips FILE` take `--body`,
  `--out DIR`, `--tag` and `--only NAME,NAME`. For cycles use `--frames`
  and `--group`. For views use `--times` and `--yaws` as comma-separated lists.
- `render-a3` takes `--work`, `--clips`, `--tag`, `--refs` and `--out DIR`.
  Supply the two reference crops in the refs folder.
  `ref-overlay --render PNG --ref PNG --crown Y --sole Y --head-col X --out PNG`
  aligns the silhouette. Add `--mirror` or `--label TEXT`.
- `carry-sheet --clips FILE --out PNG` accepts `--work`, `--title`, `--yaw`.
  `aim-sheet` and `a8-sheet` take repeated `--row LABEL=CLIPS[:LOG]`,
  `--work`, `--out PNG`. For A8 choose `--kind aim|carry|look` and
  optionally override `--soldier DOC`.
- `renders DOC SHEET` reads `--clips FILE` and `--test-aim FILE` (empty
  disables extra aim clips). Choose `--arm`, `--work`, `--cols`, `--tile`
  and `--views NAME:POSE:YAW:CX,CY,CZ:EXTENT ...`.
