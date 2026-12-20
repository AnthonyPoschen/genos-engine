# Package a game

Run [package-game](../../scripts/package-game) from the game project with Python 3.9 or later.
Select the Cargo binary that starts the game.
The tool builds that binary with `cargo build --locked --release`.
It puts the executable and the selected files in one ZIP for the target.

```sh
../genos-engine/scripts/package-game --bin client --name sample \
  --features player --include assets --include missions --out dist
```

On an x86-64 Linux GNU host, this example produces
`dist/sample-x86_64-unknown-linux-gnu.zip`.
Extract the entire ZIP. Run `sample/sample`.
Windows builds keep the `.exe` extension.
On Unix, use an extractor that preserves execute permissions, such as `unzip`.

| Option | Use |
| --- | --- |
| `--bin NAME` | Select the required Cargo binary. |
| `--manifest-path FILE` | Select the game's Cargo manifest. The default is `Cargo.toml` in the current directory. |
| `--name NAME` | Set the name of the folder and executable, and the ZIP prefix. The default is the binary name. |
| `--features LIST` | Enable comma-separated Cargo features in addition to the default features. |
| `--include PATH` | Select a file or directory relative to the manifest. Repeat for each path. With no selection, the tool includes the entire `assets` directory. |
| `--target TRIPLE` | Build for one Rust target. The default is the host from `rustc -vV`. |
| `--out DIR` | Write the ZIP here. The default is `./genos-debug/packages` in the current directory. |
| `--help` | Show the options and exit. |

## Build requirements and limits

Each target requires Rust support, a linker, the platform libraries, and a game that builds for that target.
The tool uses the executable that Cargo reports for the selected target.
The tool does not install SDKs, collect system libraries, sign binaries, or create macOS app bundles.
A successful build alone cannot prove that a player can run the game on another machine.

Prepare game files before you run the command.
The ZIP preserves paths relative to the manifest.
The game must locate those files relative to its executable.
Include each required directory, including any [cooked assets](asset-loading.md).
The tool does not infer dependencies from scenes or change absolute paths.

If the build fails, the previous ZIP stays in place.
Missing selections, symbolic links, checkout directories such as `.git`, and Git LFS pointers stop the command.
Fetch the actual asset if the command reports a pointer.
Keep the output directory outside the selected directories.

## Verification

Run `python3 scripts/tests/test_package_game.py` from the engine root.
The test builds a small Cargo project, extracts the game, and runs it with its asset.
It also checks failed builds and invalid inputs.

Before distribution, extract the ZIP outside the checkout on the target platform.
Start the game from another directory.
Check the opening scene, sound, controls, and exit.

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
The game process sets its working directory to the executable directory.
It opens only that scene and resolves Rhai scripts from the same root.
It bypasses the editor catalogue, toolbar, settings, command server and
drive arguments. Closing the window ends the session. The project handles
Escape, menu choices and its own screens.

This host still builds the editor library for shared Play, vehicle, sound
and menu code. It does not start an editor session. The installation
directory must be writable for project caches and logs.

| Game option | Effect |
| --- | --- |
| `--frames N` | Draw a positive number of frames, save the final frame as `game.png` and exit. |
| `--out DIR` | Write the game log and capture here. Relative paths use the caller's directory. The default is `genos-debug/game` beside the executable. |
| `--help` | Show the game options and exit. |

Run `cargo test -p genos-scene-program --features mesh --test installed_game`
to check that a game with a scene called `room` can load its own script.
Run `cargo test -p genos-editor-dock --test workspace standalone_play`
to check that a game without controls draws no UI and that disabled
choices ignore the pointer.
