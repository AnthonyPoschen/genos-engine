# Workspace configuration

The editor opens the scene with a small toolbar. A project can add controls
only for the objects that need them. For example, show a height slider when
a light is selected, use the author's colors, and change just the slider's
label in one project.

## Which file wins

The editor reads these layers on startup. Later layers replace individual
fields, including fields inside a component with the same ID.

| Order | Layer | Source |
|---|---|---|
| 1 | Engine | [Shipped defaults](../../../crates/editor-dock/src/ui_defaults.json) compiled into the editor |
| 2 | System | `$XDG_CONFIG_HOME/genos/editor.json` or `~/.config/genos/editor.json` for this user. `--ui-system FILE` overrides the path |
| 3 | Project | `.genos/editor.json` in the working directory. `--ui-project FILE` overrides the path |
| 4 | Session | Live changes in this editor process. Empty on startup |

Both files are optional JSON objects. The editor reads regular files and
creates directories on an explicit save. It refuses symlinks at the file
path and rejects changes if either file has changed since loading. Fix a
malformed file and reload. A failed reload leaves the current layout in place.
A startup failure shows the engine defaults and reports the error through
`editor.context` under `ui.error` and on stderr.

## Build a contextual control

1. Call `editor.ui` with `{}`. Check `effective`, `layers.paths`, `layers.patches` and `layers.origins`.
2. Call `{"action":"bindings"}` for the catalog, or `{"action":"bindings","binding":"selection.y"}` for one target. Check the type, supported widgets, bounds, step, choices, access and availability. A missing selection can make a supported binding unavailable until an object is selected. A target with no supported widgets cannot be bound.
3. Send the following request. Change `validate` to `apply` to show it live.

```json
{
  "action": "validate",
  "patch": {
    "theme": { "accent": "#7AE4CE" },
    "panels": { "ask": { "width": 460 } },
    "components": {
      "lamp_height": {
        "bind": "selection.y",
        "widget": "slider",
        "label": "Lamp height",
        "when": { "kind": "light" },
        "min": 0, "max": 12, "step": 0.1,
        "width": 256
      }
    }
  }
}
```

4. Use `{"action":"save","scope":"system"}` to keep all session changes for this user. Use `project` for changes the team should share. Save transfers only the session patch and clears it on success. A higher layer can still win.
5. To change just the label in this project, send `{"action":"apply","scope":"project","patch":{"components":{"lamp_height":{"label":"Altitude"}}}}`. An explicit file scope writes that file immediately. For a file that stands alone on other machines, include the binding in the project too.

An ID refers to one component across all layers. In an edit, `null` removes
an override from that layer and reveals any lower value. An inherited
component can be hidden with `"visible":false`. Use `{"action":"reload"}`
after a manual file edit. Session changes stay active. `--drive` accepts
the same operations with `"do":"ui"` added to the request.

## Target and reuse controls

Use the same `when` conditions on inspector rows, components and tool
presets. Each pinned panel tests its own object. A tool opens on the
selected object. It never changes the scene just by appearing.

| Condition | Matches |
|---|---|
| `scene` | One declared scene name |
| `kind` | One of `solid`, `wall`, `floor`, `light` or `model` |
| `objects` | Any listed handle in the required `scene` |
| `groups` | Membership in any listed group |
| `tags`, `components` | All listed tags and all listed components |

All supplied conditions must match. Each list takes 1–64 distinct entries.
Scene and label names are case-sensitive. Use `editor.context` to get the
selection's `handle`. For the project server, read `author.selection` or
use `read_scene` for `solid:N`. For a standalone document the editor
reports `kind:index:generation`. Use the returned handle instead of the
object's display name or its position in a list.

### Save a preset for later

For example, this `editor.ui` request labels two blocks and saves a disabled
preset in `.genos/editor.json`. The project server requires the current
`selection_id` on changes. Omit that field for the standalone HTTP editor.

```json
{
  "selection_id": "…",
  "action": "apply",
  "scope": "project",
  "patch": {
    "objects": {
      "yard": {
        "solid:1": {"groups":["Courtyard"], "tags":["stone"], "components":["Cover"]},
        "solid:7": {"groups":["Courtyard"], "tags":["wood"], "components":["Cover"]}
      }
    },
    "tools": {
      "Cover height": {
        "enabled": false,
        "when": {"scene":"yard", "kind":"solid", "groups":["Courtyard"], "components":["Cover"]},
        "sliders": [{"field":"height", "label":"Height", "min":0.25, "max":8}]
      }
    }
  }
}
```

The labels are editor metadata. They do not add runtime components or
inspect a game's ECS. Add `"tags":["stone"]` to the selector to restrict
this example to the stone block. Use `"when":{"scene":"yard","objects":["solid:7"]}`
for the wooden block alone, or `"when":{"kind":"solid"}` for all solids,
including ones added later. A preset needs at least one condition beyond
the scene. To reuse it for this session, call `editor.ui` again.

```json
{
  "selection_id": "…",
  "action": "apply",
  "scope": "session",
  "patch": {"tools": {"Cover height": {"enabled": true}}}
}
```

Set `enabled` to `false` to hide it or to `null` to clear the override and
return to the saved choice. To delete a definition in a layer, set its
name to `null` in that layer after clearing any higher overrides. Lists
replace the previous list. Look in `effective.tools` and `effective.objects`
before editing. Inspect `layers.origins` if an override seems to have no
effect. Session changes last until the editor or project worker exits.
Closing a project window can leave its worker running.

### Offer a preview with editor.tool

Use `editor.tool` with `name`, `sliders` and either `targets` or `when`.
The optional top-level `scene` checks the current document when registering.
Use `when.scene` to restrict future matches. With explicit `targets`,
supplying `scope` converts the current objects to a scene and handle list.
For example, pass `"targets":[{"handle":"solid:7"}],"scope":"project"`.
The server also accepts a unique name or a native kind and ID.

- Omit `scope` and `enabled` with explicit targets for a one-time offer.
  **Pin** keeps that offer in the open document.
- Use `scope: session` for a reusable temporary tool. Selectors default to
  this scope. Use `project` or `system` to keep it across restarts. System
  scope applies across projects, including scenes with the same name.
- New presets default to enabled. Use `editor.ui` to change a named preset.
  A layout can contain up to 64 presets. The selection card lists active
  matches. `tools.presets` also lists inactive presets.
- A preview uses the matching objects that support its fields when opened.
  Each slider range must include the targets' current values. **All** is
  opt-in for 2–64 targets. Larger sets offer single-object editing only.
  **Done** or **Discard** closes a preview and leaves its preset available.

## Customize Inspect by object kind

Use `editor.ui` with `{}` to see `effective.inspectors`, `inspector_fields` and
a ready-to-validate `inspector_example`. Start from the current array for the
kind you want to change. A higher layer replaces that array in full. Other
kinds keep their own layouts. An empty array clears the body of Inspect.
A patch with `"light": null` removes that layer's light override.

For example, send this to `editor.ui` to try the default mode switch with a
narrower Brightness slider and a height control for one scene.

```json
{
  "action": "validate",
  "patch": {
    "inspectors": {
      "light": [
        {"bind": "light.mode"},
        {"bind": "light.brightness", "max": 2, "step": 0.05},
        {"bind": "light.warmth", "when": {"mode": "white"}},
        {"bind": "selection.color", "widget": "color", "when": {"mode": "rgb"}, "submenu": {"mode": "page"}},
        {"bind": "selection.y", "label": "Height", "when": {"scene": "room"}},
        {"bind": "object.tuning"}
      ]
    }
  }
}
```

Use `apply` to see the change live, then `save` with `system` or `project`
scope to keep it. Each of `light`, `solid`, `wall`, `floor` and `model` accepts
up to 64 ordered rows. Each pin resolves the rows against its own object.

- Use `bindings` to query widgets, limits and availability. Rows accept
  `bind`, `widget`, `label`, slider `min`, `max` and `step`, and [target conditions](#target-and-reuse-controls).
  Light rows can also filter by `when.mode`. Both conditions must match.
- To show only RGB controls, omit `light.mode` and use unconditional
  `light.brightness` and `selection.color` rows. For white lights use
  `light.brightness` and `light.warmth`. The [picker](README.md#the-window)
  previews the result without changing the size or position of Inspect.
- `object.links` follows asset references. `object.tuning` expands active
  sessions that target this object, such as the sun clock. `object.details` includes the full
  object description and its links and tuning rows. The agent can always
  inspect the bill of materials regardless of the visible rows.
- Bindings with `surface` set to `inspect` describe inspector controls.
  The `readable` and `writable` flags govern direct `editor.ui` calls.
  For a light, `selection.color` also advertises `inspector_widgets.light`.
  Query `editor.context` for the [active mode and picker](agent-inspection.md#contextual-tools).

## Place a submenu

Color pickers and choice lists use the same placement rules in Inspect,
Settings and the viewport. Query `editor.ui` with `{}` for `submenu_fields`
and `submenu_example`. A binding that offers a child menu reports
`submenu_widget` in the binding catalog. The shipped light inspector uses
`page` for Color. A color widget without a placement opens an attached
picker on the right. A choice widget cycles on click until you give it a
`submenu` object. Use `"submenu": {}` to open the list with default placement.

In RGB mode, open **Color**, choose a swatch and press **Back**. The
header stays in place and the Color row shows the new value.

![Light 5 before opening Color, in the picker, after choosing orange and back in Inspect](../img/editor-light-picker.png)

| Submenu option | Effect |
| --- | --- |
| `{"mode":"page"}` | Replace the parent body, retaining the header. Back or Escape returns to the previous controls. Omit `side` and `offset`. |
| `{"mode":"attached"}` | Share the parent's outline and align the child with its row. Open on the right, then try left, below and above as space permits. |
| `{"mode":"attached","side":"below"}` | Prefer the bottom edge. Other choices are `right`, `left`, `above` and `auto`. The explicit `auto` option prefers the side away from the scene object. |
| `{"mode":"floating","side":"left"}` | Follow the parent with a gap and a separate outline. Omitting `side` prefers the right. |
| `{"mode":"fixed","offset":[419,64]}` | Place the child's top left 419 pixels right and 64 pixels down from the parent's top left. Both shapes share one stepped outline. |

Fixed placement requires two signed pixel offsets and omits `side`. The editor
clamps the child to the window when necessary. For a row in Inspect or Settings,
the parent is the whole panel. A viewport component is its own parent. A page
can expand a small component to give its controls enough room. In a
small window the attached picker can cover the inspector body while leaving
the header available. Drag either header on a movable inspector. Attached
and fixed menus stop together at the viewport edge. Escape or a click
outside dismisses the submenu first. The scene selection stays intact.

For example, this patch puts a light swatch in Settings with its picker
attached to the right and offset down by 48 pixels. Use `apply` to preview it.

```json
{
  "action": "validate",
  "patch": {
    "components": {
      "tint": {
        "surface": "settings",
        "bind": "selection.color",
        "widget": "color",
        "when": {"kind": "light"},
        "submenu": {"mode": "fixed", "offset": [340, 48]}
      }
    }
  }
}
```

Changing placement clears incompatible inherited fields. For example, a
project that sets `page` clears the system layer’s side or offset for that
component. Inspector arrays replace the whole page for a kind. Copy its
other rows when changing one menu.
Use `editor.context` → `submenu` to check the component, binding, mode,
resolved side and the parent, trigger and child bounds in window pixels.

## Add a Settings row

Use `"surface":"settings"` on a component to place it in the compact menu.
The default surface is `viewport`. Settings controls follow the menu width
and row positions. The component's floating position and dimensions only
apply on the viewport. The binding, label, accent and visibility conditions
work on both surfaces.

For example, validate this request with `editor.ui`. Then use `apply` to try
the row for this session. Select a light and open Settings. The height slider
should disappear when the selection changes to a wall. To keep the same
patch with the project, specify `"scope":"project"` on the apply request.

```json
{
  "action": "validate",
  "patch": {
    "components": {
      "lamp_height": {
        "surface": "settings",
        "bind": "selection.y",
        "label": "Lamp height",
        "when": { "kind": "light" },
        "min": 0,
        "max": 10,
        "step": 0.5
      }
    }
  }
}
```

`cargo test -p genos-editor-dock --test editor_ui a_project_can_add` checks
that a saved row loads after restart, respects the selection and commits
one edit on release.

## What can change

- **Theme** accepts the eight `#RRGGBB` color roles in the shipped file. They style the floating workspace, including Settings. The game keeps its own styles.
- **Panels** accept `x`, `y` and `width` in window pixels. See the defaults for their names. Unspecified positions retain automatic placement. The editor keeps the panel inside the window where space permits.
- **Components** accept `bind`, an optional `surface`, `widget`, `label`, `visible`, `accent`, `x`, `y`, `width` and `height`. Up to 64 IDs can be defined. Without coordinates, controls stack on the right while there is room. Use [target conditions](#target-and-reuse-controls) to restrict them to a scene or the primary selection. Floating controls hide while a workspace panel or preview is open.
- **Widgets** default to the first supported widget. Use a readout, button, toggle, choice, slider or light color widget. A choice can cycle or open a [submenu](#place-a-submenu). A slider can narrow the binding's range with `min`, `max` and `step`. The number follows a drag, release commits it, and Escape cancels the drag.
- **Values** use `{"action":"read","binding":"setting.fog_on"}` and `{"action":"write","binding":"setting.fog_on","value":true}`. Use a choice's numeric value. Omit the value for a button. Query again after writing to check the live result.

Saving UI stores the control definitions. A human change to a selected
object uses the [scene override and undo paths](README.md#what-the-editor-saves).
Native settings follow their existing menu behavior. An agent write to a
selected field uses the agent's edit history. For a temporary preview with
Before, After and Discard, use [editor.tool](agent-inspection.md#contextual-tools).

## Expose a value

The [live scene adapter](../../../crates/scene-program/src/live_scene/bindings.rs)
uses the existing menu definitions and current panel rows. Add a setting to
the menu with a stable key, its readback, allowed values and existing action
handler. For rows with several controls, register a distinct key for each.
The editor looks up live IDs before dispatch. Add editor-only fields
and commands to the [binding registry](../../../crates/editor-dock/src/window/custom/registry.rs).
All writes pass through typed handlers. A configuration file cannot run
scripts, operate the microphone or dispatch arbitrary MCP commands.

## Verification

- `cargo test -p genos-editor-dock --test submenu_config` checks placement discovery, validation and overrides across restarts.
- `cargo test -p genos-editor-dock --lib workspace::submenu` checks the outline, including joined steps and gaps. The pin tests exercise the built-in picker page, both drag handles, right-side defaults, live settings choices and the picker on all three surfaces.
- `cargo test -p genos-editor-dock --test lamps inspect_shows_the_sun` checks that selecting a sun and then a lamp keeps the sun clock off the lamp.
- `cargo test -p genos-editor-dock --test inspector_config` checks discovery, conditional controls, invalid patches, an independent wall layout and layer precedence across restarts.
- `cargo test -p genos-editor-dock --lib workspace::pins` checks the rendered controls and hit areas, independent lights, mode switching, one undo per drag and dismissal without losing selection. It also replaces Inspect during a drag to catch an invisible picker holding the edit lock.
- `cargo test -p genos-editor-dock --test editor_ui` checks scope precedence on restart, validation, live IDs, pointer hit areas, undo and scene overrides.
- `cargo test -p genos-editor-dock --lib ui_layers` checks conflicting external edits, invalid layers and reset behavior.
- `cargo test --release -p genos-scene-program --lib live_scene::bindings` checks the menu catalog and writes against a live scene.
- `cargo run -p genos-editor-debug -- --check` exercises a selection binding and a session patch.

Workspace layout stays local. The editor owns it, the layer order determines
the result, and no state is replicated or predicted. Game servers do not
read editor configuration.
