# Package a game

Run the [Rust packager](../../scripts/rust-package) from the game root.
Use a locked game manifest and finish generating source assets first.

```sh
cargo run --locked --release --manifest-path ../genos-engine/Cargo.toml -p genos-package -- --bin client --name sample --features player --include assets --include missions --out dist
```

On Unix, [package-game](../../scripts/package-game) forwards the same options.
The tool asks Cargo for the release executable. Each target gets its own
`<name>-<target>/` directory. The tool builds in a temporary directory
and replaces the previous generated directory only after packaging succeeds.
Keep personal files outside that directory.

| Option | Purpose |
| --- | --- |
| `--bin NAME` | Select the required game binary. |
| `--manifest-path FILE` | Select the game's manifest. Defaults to `Cargo.toml` in the current directory. |
| `--name NAME` | Set the executable name and archive prefix. Defaults to the binary name. |
| `--title TITLE` | Set the macOS app name. Defaults to the executable name. |
| `--features LIST` | Enable comma-separated Cargo features in addition to default features. |
| `--include PATH` | Select a project file or tree relative to the manifest. Repeat for each path. Defaults to `assets`. |
| `--exclude PATH` | Skip a subtree when walking a selection. Explicit includes still apply. Repeat for each path. |
| `--cook-geometry` | Cook missing or stale geometry for selected models before building all targets. |
| `--cooked-only` | With `--cook-geometry`, omit source models and their external buffers from the release. |
| `--cook-only` | Prepare geometry and stop before compiling or packaging the game. |
| `--require-gcook` | Check existing sidecars without repairing them when used alone. |
| `--target TRIPLE` | Select a Rust target. Repeat for multiple targets. Defaults to the host. |
| `--dlaa-dir DIR` | Include the prepared DLAA adapter, NVIDIA release runtime and license for x64 Linux GNU and Windows. Other targets skip this option. |
| `--runtime-dir DIR` | Supply Linux libraries, Windows DLLs or the directory containing `libMoltenVK.dylib`. |
| `--steam APP DEPOT` | Supply two positive numeric IDs for one target. |
| `--out DIR` | Select the parent directory. Defaults to `./genos-debug/packages`. |
| `--help` | Show the options. |

With `--cook-geometry`, each selected GLB or glTF brings its matching
`.gcook` into the package. Other `.gcook` files stay out. Include all
external buffers and images. Each target verifies the staged copies before
publishing the local release. See [geometry checks](loading.md#check-cooked-geometry-before-packaging).

Use `--cook-geometry --cooked-only` to ship self-contained `.gcook` files.
Select the source models, buffers and images as usual. The packager keeps
external images in the release and leaves the project sources intact.
It checks each staged record against the original model and its dependencies.
The ZIP stores compressed records without compressing them again.
Add `--cook-only` to prepare the project without building a release.

Distribute the ZIP directly or use the matching `content/` tree for Steam.
The ZIP adds one game directory and preserves Unix permissions.
The tool generates `app_build.vdf.in` with placeholders. With `--steam`,
it writes `app_build.vdf` for that depot instead. Packaging never contacts Steam.
The build script maps only `content/`. Keep it beside that directory.

## Package NVIDIA DLAA

Prepare the [DLAA files](../../tools/native-aa/README.md#nvidia-dlaa) on
each build platform. You can collect both sets in one directory for cross
builds. Keep it separate from `--runtime-dir`. The packager copies only the
matching adapter, runtime and license to the executable directory. It checks
the runtime against the SHA-256 digest of the v310.9.16 release library
before it creates the ZIP. A missing file or wrong runtime fails the build
and leaves the previous release in place. Check the game on NVIDIA hardware
after extraction to verify the adapter and driver.

## Requirements and checks

Each target needs its Rust libraries, compiler, linker and SDK.
Linux builds use `ldd` and search `$ORIGIN/lib` first. For ALSA, the game
prefers the system library to match the installed audio plugins. A bundled
copy in `lib/fallback` covers hosts without ALSA in the system directories.
On GNU Linux, `--runtime-dir` adds a linker search directory. Supply the
linker names, versioned shared objects and optional flat `licenses/` directory.
The packager runs `ld.so --list` against these libraries before staging them.
The host supplies glibc, the compiler runtime and graphics drivers.
Check library versions against the oldest supported system.
The tool copies recognized notices from `/usr/share/licenses` when available.
Review the final notices against the dependencies on the build host.

Windows keeps the `.exe` suffix. Include additional DLLs through `--runtime-dir`.
Linux and Windows use the system Vulkan loader.
On macOS the packager checks MoltenVK with `lipo`, puts it in
`Contents/Frameworks` and runs `codesign` with an ad hoc identity.
Without `--runtime-dir`, it searches `VULKAN_SDK/lib` and the Homebrew library directories.
Prepare distribution signing and notarization separately.

Select every required asset, including [cooked assets](asset-loading.md).
The tool rejects symlinks, incomplete `.build.*` directories, checkout metadata,
missing files and Git LFS pointers. Keep output outside selected trees.
Run `cargo test --locked -p genos-package` to exercise both distribution paths.
Launch an extracted game outside the checkout on each target before shipping.

## Start a game that uses Play

Add `--include materials.txt` to ship [material settings](editor/README.md) with the game. The game reads this optional file beside its executable on startup. Use `anisotropy 8` for the default. The game accepts 4, 8 or 16 for `--material-anisotropy N`. This overrides the file.

Give the game its own binary. Pass the window ID, title, installed scene path
and project callback to [launch_game](../../editor/src/game.rs).

```rust
fn main() {
    genos_editor::launch_game("sample", "Sample", "assets/scenes/start.scene", open);
}
```

The callback has the same signature as the [Play callback](editor/README.md#preview-project-controls).
The game resolves content beside the executable or in the macOS bundle’s `Contents/Resources`.
It opens only that scene and resolves Rhai scripts from the same root.
It bypasses the editor catalogue, toolbar, settings, command server and
drive arguments. Closing the window ends the session. The project handles
Escape, menu choices and its own screens.

This host still builds the editor library for shared Play, vehicle, sound
and menu code. It does not start an editor session. For a read-only installation,
use `launch_game_with_output` and pass a writable per-user directory.
Store project recordings and player preferences outside the installation.

| Game option | Effect |
| --- | --- |
| `--frames N` | Draw a positive number of frames, save the final frame as `game.png` and exit. |
| `--out DIR` | Write the game log, pipeline cache and capture here. Relative paths use the caller's directory. Defaults to the project output directory or `genos-debug/game`. |
| `--help` | Show the game options and exit. |

Run `cargo test -p genos-scene-program --features mesh --test installed_game`
to check that a game with a scene called `room` can load its own script.
Run `cargo test -p genos-editor-dock --test workspace standalone_play`
to check that a game without controls draws no UI and that disabled
choices ignore the pointer.
