# 0045: The editor shell stays on genos-ui

Status: **Proposed**. Anthony Poschen reviews this before the live editor drops its drawer. This file does not accept itself. The prototype in this change is a headless dock beside that drawer. It does not replace it.

The living note is [`docs/systems/ui.md`](../systems/ui.md). Words are in `CONTEXT.md`.

## Context

The editor (`genos-editor`, through `genos-scene-program`) draws with `genos-ui`: a top bar, one right-hand drawer (`State.dock`), button panels, sliders, dropdowns, checks, tabs, and folds. The picture stays full-frame. A docked drawer is painted over it. [The editor checklist](../systems/editor-checklist.md) still has the picture narrowing, and a sub-viewport, unchecked.

Anthony asked for a professional editor shell: docking and resizable panels, tabs, trees and outliners, property inspectors, an asset browser with thumbnails, and more than one 3D viewport inside the window. He then asked for a curve editor and a node graph as first-class tools, sharing one set of handle primitives, both readable and writable by an agent.

`genos-ui` already lays out a retained tree and reports pointer hits. It does not open a window and it does not call Vulkan ([architecture](../architecture.md)). The renderer paints its rectangles in the overlay. [ADR 0003](0003-one-vulkan-renderer-moltenvk-on-macos.md) is one Vulkan renderer, with MoltenVK on macOS. [ADR 0007](0007-native-calls-go-to-the-system-and-vulkan.md) sends native calls to the operating system or to Vulkan, and `deny.toml` bans `winit`, SDL, GLFW, `wgpu`, `ash` (except two offline crates), `vulkano`, `x11rb`, `cpal`, `rodio`, and `tokio`. [ADR 0019](0019-agent-operable.md) requires a text drive. A GUI is not the authoring path. [The UI plan](../systems/ui/plan.md) already keeps Dear ImGui, egui, Slint, Yoga, Taffy, HarfBuzz, Parley, AccessKit, and UI markup crates out.

Animation clips stay with [ADR 0038](0038-animation-adopts-design-and-fills-gaps.md) and [`animation.md`](../systems/animation.md). This ADR is the editor graph a person or an agent edits. It is not the glTF sampler and it does not skin a mesh.

## Decision

1. Extend `genos-ui`. Do not adopt egui, iced, Slint, or Dear ImGui. The curve editor and the node graph are painted with the rectangle and segment lists the overlay already draws. They are not a chart crate and not a second UI toolkit.
2. Curves, wires, dock splits, and selection share one hit test, one drag, and one undo stack (`handles`). A point grab wins over a rectangle. Rectangles are tested last to first, so a disclosure mark painted after its row wins the hit. One drag is one undo step. A press on a key that does not move it records the selection. A drag that moves the key does not add a second step. A no-op is dropped. A new step clears redo.
3. `DockShell::inspect` and `DockShell::drive` are the same JSON. An agent reads keyframes, tangents, wires, splits, and the clear-colour viewport, and sets them, without a pointer. View changes (playhead, snap, zoom, pan, loop, tab, expand, collapse, clear colour) are live and are not undo steps. Key, tangent, insert, ease, interpolation, wire, ratio, and selection are undo steps.
4. The viewport leaf shows a clear-colour target until a later change samples a `VkImage` from this repository's Vulkan renderer. That sample stays on MoltenVK on macOS. This change does not touch the renderer, lighting, or GI.
5. The migration below deletes the editor's drawer shell. It does not delete `genos-ui`, the lighting panel, the profile graph, or `frame`. Nothing from egui, iced, Slint, or Dear ImGui is vendored here, so there is no third-party kit to remove.

## Feature matrix

Cells are what that path gives this editor. "Custom" means the kit draws pixels and this repository would still own the key, wire, and undo document.

| Need | genos-ui today, before this change | Extend genos-ui | egui (`egui_dock` / `egui_tiles`) | iced | Slint | Dear ImGui |
| --- | --- | --- | --- | --- | --- | --- |
| Resizable dock | One boolean drawer over the picture | Splits and tabs in `dock`. No tear-off yet | `egui_dock` or `egui_tiles` | Community splits, not a dock | Layout in `.slint` | Docking branch is the strongest of the four |
| Tabs | Menu tab strips | One bottom strip (curves, nodes). More leaves can host the same strip | Yes | Yes | Yes | Yes |
| Tree / outliner | Folds, not a tree | Rows, disclosure, expand and collapse | `egui` trees, immediate | Custom | Yes | Yes, immediate |
| Property inspector | Sliders, checks, dropdowns | Text for the selected row. A grid is later | Yes | Yes | Yes | Yes |
| Thumbnails | No image in the tree | Still no image. A thumbnail is a later texture | Needs a texture id | Needs a texture | Image element | Needs a texture id |
| Several 3D viewports | Overlay on the full picture | One viewport leaf. More leaves are the same target type | A texture per panel | A widget per surface | A widget per surface | A texture per panel |
| Vulkan image in a panel | The renderer has no sub-viewport | A later sample of our `VkImage` into the leaf | An `ash` backend is banned | `wgpu` is banned | Software, GL, or Skia. No MoltenVK path | Backends are `ash` or C++. `ash` is banned |
| MoltenVK | The UI crate calls no Vulkan. The renderer does | Unchanged. The later sample uses the same device | Only if we wrote a backend without `ash` | `wgpu` on macOS is Metal | Skia on macOS is Metal | Only with a backend we would have to write |
| Agent drive ([ADR 0019](0019-agent-operable.md)) | Retained tree. The editor shell was not a JSON document | `inspect` / `drive` now. MCP catalogue is step 2 of the migration | Immediate mode. The document would be a second model | The Elm model is not our tree | The markup tree is not our JSON | No retained tree |
| Curve editor | The profile graph is a line of averages. No keys | Keys, Hermite or Bezier tangents, X/Y/Z colours, ruler, playhead, zoom, pan, snap, loop, property tree | `egui_plot` is a chart. Keys and tangents would be custom paint plus our document | No DCC curve editor | No DCC curve editor | Custom C++ paint plus our document |
| Node graph | None | Ports, one wire per input, cubic connectors, same hit and undo | `egui_node_graph` or `egui-snarl`, plus our document for MCP | Custom | Custom | ImGui node extensions, plus our document |
| Accessibility | No screen reader | Still none. The retained tree is the place a later reader would walk | Partial | Partial | The strongest of the four | Poor |
| Maintenance | This repository | `genos-json`, already ours. No new UI crate | A rewrite of the lighting panel, and a banned Vulkan crate unless we avoid it | `winit` and `wgpu` are banned | GPL-3.0 is outside the `deny.toml` allow list (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, MPL-2.0, CC0, CDLA) | A C++ tree beside the Rust one |

The curve row and the node row decide the toolkit. `egui_plot` plots samples. It does not store a key, a tangent, a playhead, or an undo step. `egui_node_graph` and `egui-snarl` draw ports. An agent still needs a document it can read and set. That document, the hit test, and the undo stack are one module either way. Putting them in `genos-ui` avoids a second model and stays inside ADR 0007.

iced fails ADR 0007 (`wgpu` and `winit` are banned) and ADR 0003 (`wgpu` on macOS uses Metal). Slint's GPL-3.0 licence is not on the allow list, and its renderers are not this Vulkan device. Dear ImGui has the best docking and still has no retained tree, weak accessibility, and a Vulkan backend this repository does not accept. egui is the closest of the four, and it still needs the document this ADR puts in `genos-ui`, plus a Vulkan backend ADR 0007 does not allow.

## Shared primitives

A **grab** is a point (a key, a tangent handle, a port, a playhead) or a rectangle (a row, a node header, a splitter, a tab, the plot, a disclosure mark). `hit` returns the closest point inside its radius. If none qualifies, it returns the last rectangle that contains the pointer.

A **key** is a time, a value, an incoming tangent offset, and an outgoing tangent offset. Offsets are in the same units as the key (seconds and value), relative to the key. An incoming offset normally has a negative time.

A **span** is cubic:

- Hermite. Time is linear in the parameter `u`. The value is the cubic Hermite basis on the two values and the two slopes. A slope is the tangent's value offset divided by its time offset, and a near-zero time offset is a flat slope. Dragging one tangent mirrors the other through the key.
- Bezier. Time and value are both the cubic Bezier on the key and the tangent tip. The two tangents move independently.

These are the definitions in `handles::bezier` and `curve::hermite`. No paper is cited, and the code does not claim one. glTF cubic-spline tangents (Khronos glTF 2.0, animation sampler) are a different storage. [ADR 0038](0038-animation-adopts-design-and-fills-gaps.md) keeps that sampler on the animation cook. This editor does not read or write it.

An **ease** rewrites tangent offsets. `in_out` puts a flat handle one third of the span on each side. With flat Hermite slopes, the midpoint of the span is halfway in value, because the basis at `u = 0.5` with zero slopes is `0.5`. `in` and `out` bias one handle. They are presets, not a second interpolator.

A **wire** joins an output port to an input port. One input has at most one wire. An output does not connect to an output, and an input does not connect to an input. The drawn connector is a cubic Bezier in panel pixels. That curve is decoration. It is not a key span.

**Undo** is one enum: keys (a move of values or tangents), insert, remove, node move, wire, split ratio, selection, interpolation. `inverse` swaps before and after. Insert and remove swap with each other.

## Prototype

`DockShell::editor` lays out four leaves at 1280×720: an outliner, a viewport, an inspector, and a bottom leaf. The bottom leaf is the curve editor or the node graph. The viewport fills with the clear colour `[0.15, 0.42, 0.62]` from a 64×64 target. The curve leaf shows Scale X, Y, and Z in red, green, and blue, a ruler, a playhead, and tangent handles on the selected channel. The node leaf shows Scale outputs X, Y, and Z plugged toward Preview. Keys and tangent handles drag. Node headers drag. Splitters drag. The ratio stays in `0.15..=0.85`.

`debug/ui` (`genos-ui-debug`) runs that script with `--check` and writes `./genos-debug/ui/metrics.json`. `--out` overrides the directory. `GENOS_UI_OUT` applies only when `--out` was omitted. `--mutate skip_undo` leaves the key move in place so the check fails. The binary opens no window.

## Migration

Each step is its own change. This ADR's change is step 1 only.

1. **This change.** `DockShell` and `genos-ui-debug` sit beside the drawer. The live editor still uses `Program::top_bar`, `State.dock`, and the Objects panel.
2. **Host.** The editor window draws `DockShell` in the overlay. `editor.ui_inspect` and `editor.ui_drive` register on the MCP catalogue with this same JSON.
3. **Viewport.** The viewport leaf samples a `VkImage` from the existing renderer. Still one Vulkan device, MoltenVK on macOS. No lighting or GI change in that step unless the sample itself needs a copy.
4. **Pages.** Editor pages move into dock leaves. The picture is the viewport leaf, so a docked panel no longer covers it. That is the checklist row that is still open.
5. **Delete the drawer.** Remove the editor-only drawer shell: the top-bar page switch that only opens the drawer, `State.dock` as the editor layout, and the floating Objects panel once the outliner replaces it. The lighting panel, the profile graph, and `frame` stay.

## Agent control and verification

Drive and proof go through text.

- Commands: `DockShell::drive` with `op` of `undo`, `redo`, `select`, `key`, `tangent` (`side` `in` or `out`), `insert_key`, `ease` (`in`, `out`, `in_out`), `interp` (`hermite`, `bezier`), `wire` (`output` `0` clears the input), `ratio`, `playhead`, `snap`, `zoom`, `pan`, `loop`, `tab` (`0` curves, `1` nodes), `expand`, `collapse`, `clear` (`color` is three numbers).
- Readback: `DockShell::inspect` returns panels, ratios, selection, expanded rows, the value at the playhead, the clear target, channels with keys and tangents, wires, node positions, undo and redo lengths, and the grab list.
- Harness: `cargo test -p genos-ui --test shell` and `genos-ui-debug --check`. `--mutate skip_undo` must exit non-zero. A miss does not move a key. An empty undo is an error. A wire from an output to an output is an error. Two shells given the same commands return the same inspect text.
- Not in this change: the MCP catalogue entries. They are migration step 2. Until then the probe is the shell API and the debug binary, not a socket.

## Consequences

- The editor grows inside one crate. Docking in this prototype is splits and tabs, not a Unity-style tear-off. That gap is named here so a later step does not pretend the prototype closed it.
- Accessibility stays behind Slint. A screen reader would walk the retained tree. AccessKit stays out, as the UI plan already says.
- Curve data in the shell is editor state. It is not an animation clip, and saving it into a glTF sampler is a later animation change, not this one.
- The clear-colour viewport can lie about a scene. `inspect` reports `"shown": "clear"` so a reader can tell. A real image changes that field in the viewport step.

## Rejected

- Adopting egui, iced, Slint, or Dear ImGui, including for the curve plot or the node view only. The matrix is the reason.
- Deleting `genos-ui` or the lighting panel as "the superseded kit". The kit this migration deletes is the editor drawer shell, in step 5.
- Sampling a scene image in this change. That needs the renderer. The placeholder is the clear colour.
