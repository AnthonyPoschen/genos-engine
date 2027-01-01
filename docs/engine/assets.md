# Art assets

Art that the engine draws lives under `assets/`. Git LFS stores the bytes. Git stores the pointers, the credits, and this note.

## Layout

```text
assets/source/<name>/    untouched originals, plus a credits file
assets/built/<name>/     engine-ready files, when conversion is not cheap
assets/test/             engine test fixtures, not game art
```

Game art is organised by thing: a family folder per weapon or character, libraries for shared attachments, magazines, clothing and materials, and a manifest on each item. That layout, the manifest and the mount standards are in [asset organization](../systems/asset-organization.md).

## Test fixtures

Engine tests that need a real asset read it from `assets/test/`, never from production art. Production art can then be deleted or rebuilt without breaking a test. Every fixture name starts with `test_`, so nobody takes it for game art. Do not reference a fixture from a game scene or a production asset.

```text
assets/test/rigs/test_humanoid.skeleton      the standard humanoid skeleton (57 bones)
assets/test/anims/test_humanoid_*.clips      locomotion, directional, combat, aim, hands, rifle and pistol clip sets
assets/test/anims/test_humanoid.anim         the humanoid animator
assets/test/meshes/test_mannequin.json       a rigid-segment mannequin on the skeleton, weighted, with a weapon socket and slot
assets/test/meshes/test_rifle.json           a rifle with grip_r, foregrip_l and one attachment slot per socket
assets/test/meshes/test_rifle/test_<slot>.json   the rifle's attachments
assets/test/meshes/test_pistol.json          a pistol with its own sockets
assets/test/materials/test_*.recipe          a metal, a dielectric, a coated dielectric and a tintable recipe
```

The skeleton, clip sets and animator are copies of the first soldier's, kept as fixtures when the production character art was removed on 8 Dec 2026. `crates/meshkernel/examples/test_fixtures.rs` builds the meshes with kernel commands. After a change to it or to the test skeleton, run it from the repository root, then `genos-assets sync` and `genos-assets check` (0 findings):

```sh
cargo run -p genos-meshkernel --example test_fixtures
```

The meshes are Git LFS like other mesh documents. A test that reads one skips when it finds the LFS pointer text, so a clone without the bytes still passes.

`assets/source/<name>/` is the archive or the files as the author published them. Do not edit those bytes. An agent-editable source directory (`gsrc`, [ADR 0044](../adr/0044-agent-source-assets.md)) is a working copy and does not live in this tree. Put a `CREDITS.md` next to them with the source URL, the checksum, the licence, and who to name.

`assets/built/<name>/` is what the engine loads. Sponza is stored here as a glTF in metres (positions from the OBJ centimetres, times 0.01), with PNG textures. Parsing the 22 MB OBJ and decoding the TGA pack is not cheap enough to repeat on every build, so the built files are in LFS. `cargo run -q -p genos-tools --bin fetch-sponza -- --out assets/built/sponza` is the way to pull the originals again, check the checksums, and rewrite the built files.

A conversion that is one small decode with no third-party archive tool can run at build time instead of landing in `assets/built/`. Say which choice a new asset uses in its `CREDITS.md`.

## Viewing Sponza

The lighting debug binary draws `assets/built/sponza/sponza.gltf`. The scene name is `sponza`. With no `--checkpoint`, it stands at the first checkpoint, the atrium.

```sh
cargo run --release -p genos-lighting -- --scene sponza
```

`make lighting SCENE=sponza` runs that same binary and adds `--gpu-times 30`.

The glTF, the PNGs, and the source archives are Git LFS. Pull them when the checkout still has pointer text:

```sh
git lfs pull --include="assets/built/sponza/**,assets/source/sponza/**"
```

## Adding an asset

1. Read the licence. If the terms are missing, or they forbid redistribution, stop. Do not commit the bytes.
2. `git lfs install` once on the machine (below).
3. Put the originals in `assets/source/<name>/` and write `CREDITS.md` before the first commit of those files.
4. Either commit the engine-ready files under `assets/built/<name>/`, or generate them at build time and say so in the credits.
5. Keep a fetch script when the originals come from a URL. The script downloads only when the file is missing or the checksum does not match, then checks the checksum again.
6. Commit the files. Git stores the pointers. Push the branch normally so Git LFS uploads the objects. This account is pay-as-you-go and has no quota.

## Licence and attribution

Every asset names:

- the work, the authors, and the year
- the exact URL the bytes came from
- the sha256 of each archive
- the licence, in the author's words where the author did not use a standard name
- what must ship with the files (a copyright note, an unchanged original)

Sponza is the example: `assets/source/sponza/CREDITS.md`. The mesh is the Crytek 2010 OBJ (Frank Meinl; the 2002 model is Marko Dabrovic's), donated to the public. The PBR textures are Alexandre Pestana's pack. Morgan McGuire's 2011 note is part of that pack and stays in the credits. This tree does not use Unity Classic Sponza or any derivative of it.

## Git LFS

Install the filters once:

```sh
git lfs install
```

`.gitattributes` tracks the binary types under `assets/` (glTF and `.bin`, `.glb`, `.obj`, `.fbx`, images including `.png`, `.jpg`, `.tga`, `.dds`, `.ktx2`, `.exr`, `.hdr`, audio including `.wav` and `.ogg`, and the source archives). `CREDITS.md` and other text stay in ordinary git.

A clone that smudges LFS replaces each pointer with the bytes. A clone that skips smudge leaves the pointer text in the working tree. The engine cannot load a pointer.

## CI and cloud agents

A job that does not draw the textured scenes does not download the LFS bytes. That is the default for CI and for cloud agents.

Clone and checkout with smudge skipped:

```sh
GIT_LFS_SKIP_SMUDGE=1 git clone <url>
# or, in an existing clone:
git lfs install --skip-smudge
```

Do not `git lfs pull` the asset trees unless the task draws those scenes. Pull one asset when a job does need it:

```sh
git lfs pull --include="assets/built/sponza/**,assets/source/sponza/**"
```

Do not commit `lfs.fetchexclude`. Git LFS 3.8 applies that list to `git lfs push` as well as fetch, so a committed exclude would stop the objects from uploading. A normal `git push` uploads them. `GIT_LFS_SKIP_SMUDGE=1` does not.

The pre-push hook runs `genos-assets check` over `assets/` and `debug/scenes/`.
A working copy in `genos-debug/` can share its source key. The browser lists it,
and `genos-assets check PATH` inspects it explicitly. Project-wide checks and
repairs leave these local copies alone. Run `cargo test -p genos-assets --test references project_check_distinguishes` to verify that a duplicate in `assets/` still fails.

Do not point a checkout at `$HOME` to store these files. The lighting debug binary writes its own screenshots under `./genos-debug/`, which is gitignored and is not an LFS path.

### Rebuild Sponza

Run `cargo run -q -p genos-tools --bin fetch-sponza -- --force` to test conversion in
`./genos-debug/sponza`. Use `--out assets/built/sponza` to update the tracked
copy. Without `--force` a matching source stamp and existing glTF and buffer
skip conversion. The tool verifies both archives with `sha256sum`, uses `curl`
only for missing or mismatched inputs, and extracts them with `bsdtar`.
Compare the binary buffer directly and the decoded PNG pixels with
`magick compare -metric AE`. Compression and glTF generator metadata can differ.
