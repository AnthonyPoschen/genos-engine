# Editor

The Linux editor opens on the live scene. Find, Cells, Ask and scene settings stay in the top left. A selection brings up the actions and agent tools for that object.

Choose **Modes → Flora Studio** in the terrain viewport to [design and preview terrain groups](../terrain.md#paint-grass-and-place-trees). Save a shared library or return to the map to draw a zone.

## Goal

Find an object or project asset, inspect it, move a selection or ask an agent for a change. Keep the view clear while the agent works. Save the author's adjustments to the scene so the next run opens with them.

## Intent

- The engine does not depend on this crate. `genos-editor-dock` depends on `genos-scene` and `genos-ui`. A `cargo metadata` check fails when a crate under `crates/` that is not itself an editor crate names an editor crate. `deny.toml` bans `genos-editor-dock` except as a dependency of `genos-editor-debug` and `genos-editor`.
- On a loaded terrain scene, open **Modes** beside the toolbar. Choose **Scene**, **Cells** or **Terrain**. Scenes with a planting file also offer **Flora** (B) and **Flora Studio**. **Walk** and **Fly** change the camera without closing a tool. Escape or a click outside dismisses the menu.
- Settings, Find and Inspect float over one viewport. Parent and child links stay in the scene and move together. Only an agent reparents.
- Each scene object has an [Inspect layout for its kind](workspace-ui.md#customize-inspect-by-object-kind). An agent can still read the full bill of materials, including linked meshes, materials, textures, lights, rig, clips and problems.
- Opening an asset is a request, `Open { kind, asset }`. The kind picks the viewer. The editor handles mesh requests through its [interactive mesh loader](../mesh-workbench.md#the-editors-mesh-viewer). Other requests reach the host through `Editor::take_opens`.
- A selection is a set of scene handles. The panel shows the primary. Shift or Control click in the viewport toggles a handle in or out of the set. A click on empty viewport space, or Escape, clears the set. `P` selects the parent of the selection.
- A viewport pick hits the nearest wall, square solid, circle solid, light, or model. A model is its world bounding box. A gizmo drag writes the pose, and undo restores it.
- A menu label has no explanatory sentence. A tab label is one line and never breaks inside a word. No command is bound only to F1–F12.
- Settings shows the controls from `crates/scene-program/editor_menu.txt`. Scene includes the scene picker, checkpoint, view and lighting preset. Features holds the switches for visual effects. Perf shows the counters. Limits needs a mesh document with a skeleton. Switching scenes reloads the editor document. The menu parity test in `crates/scene-program/src/editor_menu.rs` lists the MCP commands for settings omitted from this menu.
- The rotation gizmo turns the object around its drawn center and saves its local rotation and any resulting change to its position.
- The scale gizmo saves the changed axes of the local scale and leaves the authored dimensions alone.

## Background model cooking

When the interactive editor loads a `.glb` or `.gltf` file, a background worker checks its `.gcook` file.
It writes missing or stale geometry beside the model. The current scene keeps its loaded geometry.
The next load can use the new file.

The worker checks file sizes and modification times once a second for up to 16,384 distinct model paths per session.
It watches each model, its external inputs and its output. It skips assets that the editor never loads.
If two models share an output path, the worker reports the conflict and watches only the first model.
The editor reports writes and failures in its log. Closing the editor drains the queue.
Headless checks and standalone games skip this worker. They can still use valid cooked geometry.
Run `genos-cook --sidecar FILE` to refresh a model before a headless check.

## Antialiasing

In `genos-editor`, open **Settings → Rendering → Anti-aliasing**. Choose
Off, FXAA, TAA 2x, TAA 4x or TAA 8x. The editor applies the mode immediately
and saves it with the [last view](#return-to-the-last-view). Play uses the
game preference. A launch override appears as a read-only value with `--aa`.

In the `genos-engine` project window, choose **Settings → Rendering → Antialiasing**.
The editor saves this display preference separately from the project.
For a private project-server `screenshot`, pass `aa` as `off`, `fxaa`,
`taa2x`, `taa4x`, `taa8x` (default, also `taa`), `fsr` or `dlaa`. See the [optional adapters](../../../tools/native-aa/README.md). A temporal screenshot draws 16 warmup
frames before it reads back the image.

For `genos-editor` and installed games, `--aa off|fxaa|taa2x|taa4x|taa8x|fsr|dlaa` overrides the
project choice for that run, including Play and frame captures. For example,
`genos-editor --headless --aa taa --frames 96 --out genos-debug/taa` saves
the last frame at native resolution. The editor and games default to TAA. Projects
can return a mode from `Preview::antialias`. Its default implementation reads
the existing `Preview::fxaa` preference. See [the renderer](../renderer.md)
for the supported picture formats.

## The window

### Return to the last view

A normal launch remembers the scene, camera position and direction, orbit
distance, FPS counter, light gizmos and debug light wireframes for this
checkout. The editor saves changes every two seconds and on exit under
`genos/editor-sessions` in your user configuration directory. Play and
vehicle cameras do not replace the editor camera.

Open **Settings** to switch **FPS counter** or **Light gizmos** on or off.
Hidden lamp and sun handles cannot intercept selections. The lights still
illuminate the scene. **Performance → Light wireframes** controls the
separate diagnostic drawing.

Use `--scene NAME` for the scene opening camera or `--drive` for a specific
setup. Both leave the saved session unchanged. Use `--fresh` for a temporary
session with no saved state. Captures run separately by default. Add
`--resume` to exercise the ordinary session with `--headless --frames 120`.
Explicit scenes and drives always take precedence. A launcher can pass
`--default-scene NAME` for the first run or when the saved scene is missing.

Run `cargo test -p genos-editor --test session_log -- --include-ignored`
with Vulkan to check a restart across named and scripted launches.

### Window layout

`make editor` runs `genos-editor` (`editor/src/main.rs`). The scene fills the window. The editor uses a desktop TrueType font where available and falls back to the engine’s small font.

- Press Ctrl+F or click Find. Type a name, kind or model path. Scene sorts matches by distance from the camera to the world position or model bounds centre. Switch to Best match to put exact names first. Click Any distance to cycle through 10, 50 and 250 metres and back. A sun has no location and drops out of a finite range.
- Switch to [Assets](../asset-browser.md#find-in-genos-editor) to search the project, including unused assets. Left and Right switch scope and retain the query. Up and Down move through results. Use the wheel or Prev and Next for pages. Enter or a click frames a scene object or inspects an asset. Find in the inspector returns to the list.
- Select in the scene for Inspect, Move and Ask. The editor shows [agent tools](agent-inspection.md#contextual-tools) only on matching objects. Use the Back arrow or Escape to return one page. Back keeps slider adjustments. Use Discard to reverse a preview. Escape in the scene clears selection.
- Click the pencil on a selection or in Inspect. Type to replace the name, or use the arrows to edit it. Enter or a click outside saves the [instance label](../scene.md#editor-overrides). Escape cancels. The pencil on a pinned panel works the same way. Renaming a placed model preserves its source name, asset path and sibling instances.
- Pin a selection or Inspect to keep that page open at its current position. Each pin has its own page and scroll position. Inspect, agent tools and object Ask resize from the top left. If the new page would extend past the viewport, the card shifts just enough to fit and keeps that corner when you go back.
- Drag a title or the blank part of the header to reposition a card. An unpinned panel returns to automatic placement when the camera or selection changes. A pinned panel stays in screen space. Its line follows the object when it is in view. Clicking the pin again releases the panel. The × closes it. The layout lasts for the open document.
- Choose **Inspect** on a lamp or sun. Both modes have **Brightness**. Choose **White** to adjust **Warmth** or **RGB** to open the **Color** swatch. Switching modes leaves the light untouched. Each pinned light keeps its own controls and mode for the open document.
- Click **Color** to replace the light controls with a picker in the same card. The header stays put. You can pin or move the card while picking. Back or Escape returns to the light controls. See [submenu placement](workspace-ui.md#place-a-submenu) to configure a different layout.
- Drag in the color field or hue strip, or click a preset. Reset restores the color you opened with. Click outside, press Escape or use × to close only the picker. Escape during a drag cancels that drag.
- A drag previews the light live and saves one undoable scene edit on release. Reopening the scene restores the resulting linear RGB. Lights that the Warmth slider can reproduce, including neutral white, open in White. A dark light starts in White at zero brightness. Other lights open in RGB.
- Click **Cells** and choose a cell width. Click the ground to toggle marks. On terrain wider than 256 m per cell, you can mix regional and 256 m marks. Adding a regional cell replaces the detail marks it contains. Remove the regional mark before marking individual cells inside it. A selection holds up to 4,096 marks.
- Click **Save group**, type a name and press Enter. Open a saved group to see its perimeter and immediate children. **Edit cells** exposes individual marks. **Update** saves them and **Cancel** restores the saved group. Use the back button or Escape to go up a level.
- **Grid** draws regional boundaries independently. An orange plus marks a regional cell with no saved regional membership. Hidden groups count. When terrain heights are unavailable, distant clicks on the displayed grid use the sea-level plane. Zoom in for precise placement.
- Choose **+ New subgroup**, mark cells inside the parent and save. You return to the parent to add siblings. Open a child to subdivide again. **Show all** and **Hide all** control the listed groups. **Move** offers compatible parents or the top level. Names are unique within a scene. **Rename** updates child links. To delete a group, move its children first, click × and confirm.
- Choose **Fine >** to mark 128, 64, 32 or 16 m squares. Each step halves the width. Coarser marks replace smaller ones they cover. These are editor annotations only. For example, map a runway with a row of 64 m squares and a tower with one 16 m square.
- **Cell notes** shows a local grid at the chosen size. Green outlines identify saved notes. Click a square and press Enter to save one line of up to 1,024 characters. Use Up and Down to read longer notes. A blank entry removes the note. **Done** recalls the original marks. Remove affected notes before shrinking a group.
- Use **Show** beside any group to draw its cells without replacing the current marks. The color strip beside **Hide** identifies its outlines. Adjacent cells share one thin line. A heavier line traces the group boundary. When visible groups share a cell on the same grid, extra colors run alongside its edges and rejoin at the corners. Yellow marks stay on the grid. Colors stay fixed while a group is visible. The eight colors repeat. Visibility lasts for this scene session. **Hide** removes that overlay and keeps your yellow marks.
- To check one cell, clear the selection and mark the cell. The heading gives its indices. Groups with a + cover all or part of that cell and appear first. Scroll to see more groups. A detail cell can also belong to a group through its regional parent.
- Recall a group to read its description and target elevation. Click the description or elevation field to edit it. Use one line of up to 160 characters for the description. Enter two signed whole numbers in metres for the range, such as `-40 1200`. Press Enter to save the field or erase its contents and press Enter to remove it. The range documents intent and does not change the terrain. **Update** saves your marks separately.
- **Clear** removes temporary marks. Escape cancels a name edit or closes the panel. Changing scenes clears temporary marks. Saved groups live in `.genos/cell-groups/<scene>.json` under the project root. A group from a different terrain scale cannot be recalled. [Agent inspection](agent-inspection.md) describes the marks in Ask and `editor.context`.
- Ask queues text, a [voice recording](ask-audio.md) or both. Toolbar Ask stays under the toolbar from composition through review. Its microphone records a walkthrough with timed selections, pins and camera views. Ask on a selection keeps the recording tied to that subject. Text alone uses the selection at submission.
- [Registered agents](agent-presence.md) report whether they are listening. The author sees who claims each request. Pending requests, recordings, timelines and pinned tools last for this session. The editor does not start an agent.
- The sliders icon opens Settings below the toolbar. Toggle **FPS counter** in the first row. Scene, Rendering and Performance open live controls. Joint limits appears when a skeleton provides per-bone controls. Meshes opens the viewer. Changes holds undo, redo and agent edit controls. Back or Escape returns one level. See [the menu and navigation proposal](settings-plan.md) and [how to add a Settings row](workspace-ui.md#add-a-settings-row).
- [Workspace configuration](workspace-ui.md) controls the floating panels, colors and custom controls. `--ui-system FILE` and `--ui-project FILE` select the two files. Agents use `editor.ui` to discover bindings, test a layout and save it.

- [Move the camera](#move-the-camera) with WASD, IJKL or the arrows. Hold Shift for faster travel or Ctrl for slower travel.
- The frame-rate plate appears at the bottom right of the viewport. Enable it under Settings → FPS counter or with `set_fps_counter`.
- A left click picks through the camera the renderer draws with (`OrbitCamera::picture`). Shift or Control toggles membership in the selection.
- Choose Move or press 1, 2 or 3 for the translation, rotation or scale [gizmos](gizmos.md). R also selects scale. Done hides the handles. Each drag is one undo step. Ctrl+Z undoes your last change. Ctrl+Shift+Z and Ctrl+Y redo it. Ctrl+Shift+D duplicates and Delete deletes.
- Scroll Inspect with the wheel. Click a mesh link to open its viewer.
- The editor opens the `room` scene by default. `--scene` picks another. A change of scene, or of a setting, goes through the same settings code the lighting program uses, and a new scene becomes the editor's document.
- MCP listens on port 8765 by default. Pass `--mcp-port` or set `GENOS_MCP_PORT`. The editor processes scene edits and screenshot requests each frame.
- A mesh viewer slider follows the pointer until release, even outside its row. The editor sends each changed value immediately and clamps the last position to the track. Holding still sends no repeat edits. Wear and dirt each have 256 steps. Check the row values through `editor.viewer` and the drag behavior with `cargo test -p genos-editor-dock --test viewer a_finish_drag`.
- `--material-anisotropy N` sets the [texture filter](../renderer.md#distant-texture-detail) for this run. Choose 4, 8 or 16. The option overrides the `anisotropy` entry in the working directory's optional `materials.txt`. The default is 8. The file uses one material setting per line, such as `anisotropy 4`.
- `--frames N --headless --out DIR` writes `DIR/editor.png` and quits. `--drive JSON` runs an editor command once the scene is open. `--press X,Y` sends a left click at that window pixel; the pointer stays there between clicks so a dropdown list is not closed by a jump. On the Fog page, Enabled is fog, not reflections.
- `--viewer-gpu` draws the mesh viewer with the full GPU path (the baked maps, lit, with ambient specular) on a software device too. Without it only a hardware GPU draws that path, and lavapipe gets the simpler CPU picture. Use it for headless review renders of baked materials: `genos-editor --headless --viewer-gpu --frames 40 --drive {"do":"open_file",...} --drive {"do":"viewer_view","target":[x,y,z],"distance":d}`.

The separate `genos-mesh` binary (`make mesh`) opens mesh-workbench workspaces.

### Move the camera

The editor opens in **Free** mode. Right drag turns the camera in place.
A left drag in empty space also turns the camera. Middle drag or Shift
with a left drag pans the view. The window locks the pointer during a
drag when the display server supports it.

| Movement | WASD | IJKL | Arrows |
| --- | --- | --- | --- |
| Forward and back along the view | W and S | I and K | Up and Down |
| Left and right | A and D | J and L | Left and Right |
| Up and down in the world | Q and E | U and O | |

The keys work without a mouse button. The wheel moves the camera along
the view by ⅛ second of travel per notch. A held key counts up to 100 ms
per frame. The camera keeps its speed as the view changes.

Over [terrain](../terrain.md), press `G` to enter **Walk** mode. The eye
moves to 1.7 m above the terrain. The keys and wheel follow the ground
even when you look up or down. The vertical keys have no effect. Camera
drags turn the view in place. The camera stops at the edge of the loaded
terrain. Walk follows the terrain, steps and [bridge decks](../terrain.md#static-scenery).
It slides along solid scenery and the parked vehicle.
Press `G` again to fly through objects from that position. Walk and Free
each keep their last speed.

- Hold Shift to accelerate or Ctrl to slow down. Release the key to keep that speed. Every 0.5 s doubles or halves the speed.
- Use `+` or `=` and `-` for fine steps. Eight presses double or halve the speed.
- Press `0` to restore 1.6 m/s in Walk or 8 m/s in Free and Orbit. The speed ranges from 0.25 to 8192 m/s.
- Check the bottom of the viewport for the current speed and mode.

Double-click an object to focus it and enter **Orbit** mode. The camera
aims at the centre of a solid and keeps its distance when already close.
A drag rotates around the object. The wheel and the forward and back keys change
the distance. The other movement keys orbit the object. Escape in the
viewport or a click in empty space releases focus without moving the camera.
A single click on a different object also releases focus. F and Find frame
an object without starting an orbit. A double-click on the sun turns the
camera toward it. Framing an object or starting an orbit ends Walk.
Releasing orbit returns to Free.

### Measure the renderer during a capture

Add `--performance-profile` to the editor command and redirect stdout to
a file. Match each `EDITOR_US` row to `RENDER_US` by frame number.
Both rows report elapsed microseconds, including waits. The game launcher
writes its own profile file and includes game loop timings.

Use `stream` to measure scene loading and terrain updates, including foliage.
The `step` column covers input handling after streaming. The `sync` column
includes debug commands and scene changes. Sound and panel painting share
the `overlay` column. The `draw` column includes rendering, readback and
debug processing. The `advance` column includes writing renderer samples,
simulation after the draw and any capture file writes. Compare these stages
on a moving route and a stationary view. Use a CPU sampler to distinguish
computation from time spent waiting.

Match `GPU_MS` and `CONE_MS` by `collected_at` and `slot`. With two
frames in flight, the results describe the submission two frames earlier.
The cone stages sit inside GPU lighting. Subtract their sum from lighting
on each frame before computing percentiles for the remaining work.
This remainder includes composition and other lighting work. It does
not isolate atmospheric scattering. Compare the same camera and weather
tick with atmospheric rendering disabled to measure the total difference.

For long frames, match `FIELD_MS` by the same collection number and slot.
Its five times split the `light` stage of `CONE_MS` into setup, replacement
field work (`next`), active landscape lighting (`resident`), voxel lighting
and brick borders (`apron`). Count this time only once. Match `FIELD_WORK`
by submission frame to see the number of receivers and regions, how many
visibility pairs are ready, whether the field changed and whether the
renderer could keep the point lamp contributions. A daylight update
eligible for the gradual path has `gradual=true`. Startup direct lighting
has no field times.

### Capture terrain after a camera jump

For a headless capture with opening `--drive` commands, the editor checks
the final camera position before counting frames. If the local height
samples are missing, it waits for the terrain window there. This can add
startup time. Interactive navigation still streams terrain in the background.
When the opening commands start Play, the project owns the camera and
prepares any terrain it needs. The editor skips the parked camera so its
terrain window cannot change the first frame of indirect lighting.

To check a distant site, point `--drive '{"do":"camera","target":[x,y,z],"yaw":0,"pitch":-1.2,"distance":400}'`
at a ridge beyond the opening terrain window. Replace the coordinates
with metres in your scene. Compare `--headless --frames 20` with a longer
capture. Both should show the same ridge. A sea surface in the short
capture alone indicates a race between terrain loading and capture.

### Paint grass on terrain

Press B over a terrain viewport or launch with `--grass-brush`. Drag to paint, hold Shift to erase and use Ctrl+Z for the last drag. The wheel changes the radius and Ctrl+wheel changes the length. The [terrain record](../terrain.md#paint-grass-and-place-trees) explains the export path and how to reuse a brush history.

### Preview a vehicle over terrain

Pass an opening `--drive` command after positioning the camera over resident
ground. One preview fits in a scene. Paths resolve from the launch directory.
This example uses illustrative file names and dimensions in metres.

```json
{"do":"vehicle","body":"body.glb","wheel":"wheel.glb","wheelbase":3.3,"track":1.82,"radius":0.47,"driver":[-0.634,1.55,-0.23],"view":"chase"}
```

The vehicle takes the camera's horizontal position and yaw. Model the body
at ground level between the axles, forward along −Z and up along +Y. Centre
the wheel at its hub with the outer face along +X. Four instances share its
textures. Specify the driver's eye relative to the body origin. Choose
`chase` (default), `cab` or `parked`. A second `camera` command after a parked
vehicle gives a repeatable inspection angle.

The interactive preview uses the [project audio bank](../audio.md#project-audio-banks).
Supply `assets/audio.json` in the project or pass `--audio-bank FILE`.
Without a bank the preview stays silent.
Entering a stationary vehicle starts it. Changing the view preserves the same
engine. Leaving shuts it down. The cab adds road rattle and air buffeting the
windscreen. The preview estimates hood position from wheel radius and wheelbase.
Wind comes from the terrain at that point. The listener follows the camera.
The preview has no acoustic walls. Focus loss or minimization mutes the output.
Headless and frame-limited runs keep the device closed.

To animate the cab, give the glTF nodes `steering` and `speedometer` a pivot
at their respective centres, with local Z facing the driver. Add
`steering_degrees` for the clockwise rotation at full right lock. Add
`speedometer_degrees` for the sweep from zero to full scale and
`speedometer_mps` for the speed at the end of that sweep. Positive rotation
is clockwise as seen by the driver. Omit these fields to keep the body static.

WASD, IJKL and arrow keys steer and drive. Hold back to brake then reverse.
Space stops, C changes camera and R resets. Hold right drag to look around.
V or Escape parks the vehicle and releases the camera. V resumes driving.
In `editor.context`, `camera.mode` reports `chase` or `cab` and `speed_mps`
reports signed velocity. The viewport shows km/h.

On Xbox, press Menu in a focused project viewport to start Play. In the
vehicle preview, X parks or resumes driving. Steer with the left stick,
look with the right stick and click it to change camera. RT applies
throttle, LB with RT reverses and LT applies the brake. The first 1%
of trigger travel counts as released. Braking overrides throttle and
telemetry records the applied fraction in `brake_pressure`.

[RoadCar](../../../crates/vehicles/src/road_motion.rs) uses the resident terrain,
steps and decks below each wheel. Missing ground stops travel. With
suspension enabled, a 120 Hz step integrates linear and angular velocity,
including during flight and rollovers. The chase camera pulls in near walls and overhangs.

#### Project-owned wheeled vehicles

The [headless solver](../../../crates/vehicles/src/lib.rs) lives in
`genos-vehicles`. Games supply model settings, chassis bounds and loads.
A server can borrow the terrain and parked hulls for each `step_on` call.
Use `set_read_only_world(true)` during prediction and replay. Use
`correct_rigid` on the stored chassis at the acknowledged tick for small
corrections. Use `reset_rigid` after a teleport. Both accept yaw, pitch and
roll in radians and world velocity in metres per second. Use `present_rigid`
to display an authoritative pose without applying suspension a second time.

Use `PreviewVehicle` for a complete vehicle preview. Use
[`RoadVehicle`](../../../crates/vehicles/src/road_motion/chassis.rs) for a project
that already owns its draws, attachments and camera. Both use the same
`RoadCar` and settings parser. The latter requires suspension. Set
`steering.axle` to `front` (default) or `rear`. Steering input still
describes the desired turn. On a rear-steered vehicle the back wheels
turn away from the bend. Set `drivetrain.rear_share` independently.
Zero drives only the front wheels, including at low speed.

For vehicles with suspension, call `set_contact_conditions(grip_fraction, water_mm)`
before driving a `PreviewVehicle` or stepping a `RoadVehicle`. Both apply
the grip multiplier and extra film depth to the configured tyre settings.
Repeated updates at the same depth leave the film unchanged. Pass `(1., 0.)`
when leaving a weather grid to restore the original grip and film.
Run `cargo test -p genos-vehicles recurring_rain` to check 120 wet updates
followed by a dry contact with a nonzero initial film.

Supply terrain height at each contact and pass the current obstacle index
and parked hulls to `contacts`. Pass `loads` the complete list of supported
masses before the next step. For a rigid attachment use its local mass
centre as both the support and centre. This keeps the weight moment about
the combined centre correct. Pass an empty slice after unloading.
Use `body()` for all attachments and `wheels()` in front left, front right,
rear left, rear right order. Check `readout("motion")` and
`readout("wheels")` to compare mass, centre of gravity and tyre forces.

Run `cargo test -p genos-editor rear_steering_keeps` to check steering
geometry and launch torque on the two axles.

#### Vehicle contacts

Set `collision_width_m` between track and full model width to centre the
chassis box and exclude mirrors. Use `collision_clearance_m` to put its
bottom at the height of the broad lower bodywork above the road. A narrow
part below that level would otherwise act like a full-width skid plate.
The box keeps its original top. Wheels sweep separately against walls and
sample their rolling arc over stair edges and reachable rubble. When the
chassis carries the weight, the tyres lose drive.

Set `drivetrain.crawl_torque_nm` and `drivetrain.rock_grip` together to
enable low-speed tread contact. Below 4 m/s a loaded tyre on solid geometry
can apply its drive along a face and roll around an edge. Axle torque and
friction limit that drive. Inspect the wheel contact point, normal and load
in the replay output. A rigid body contact can still stop the climb.

For a removable guard, set `impact.guard_node` to the optional hinged
glTF node. Its closed bounds form a separate collision box. A zero
`guard_kj` removes the node and its protection. An export without that
node also has no guard protection.

To repeat an approach, add a `replay` array to a parked vehicle command.
For example, use `[{"ticks":210,"throttle":1},{"ticks":90,"brake":1},{"ticks":280,"throttle":-1}]`.
One tick lasts 1/120 s. Set `replay_ticks_per_frame` to 5 and pass
`--frames 116 --capture-frames --out /tmp/approach` for a 24 fps sequence.
Each segment ends with a `vehicle replay` telemetry line. Compare
`suspension.roll_deg` and `suspension.pitch_deg` relative to the road with
the absolute orientation in `motion.up`.

The same box sweeps [standing trees](../foliage.md#intent-and-code) in
both driving modes. The nearer of a wall or tree takes the first hit.
A head-on strike stops the car or shears the trunk at contact height
and slows the car. A glancing strike can deflect it. Check
`collision.last_tree_impact` for the segment, point, normal, incoming
normal speed, impulse and whether the wood broke. A car can reverse away
from an intact trunk. Driving over a cut stump or loose branch is free.

A game can opt into [terrain damage](../terrain.md#static-scenery) by
adding fields like these to the vehicle command.

```json
{
  "impact": {
    "restitution": 0.2, "guard_kj": 110, "engine_kj": 260,
    "rear_bumper_kj": 48, "rear_drive_kj": 180,
    "pieces": {"timber": 2, "wall": 90, "support": 140}, "collapse_after": 2,
    "materials": {
      "timber": {"endurance_kj": 1.8, "yield_n": 2800, "yield_seconds": 0.14,
                 "restitution": 0.08, "crush_ratio": 0}
    }
  },
  "expose": {
    "id": "rover",
    "fields": ["motion", "suspension", "wheels", "collision", "damage", "tuning"]
  }
}
```

The contact point, its normal and effective mass determine the impulse.
Each listed role has a fracture energy in kJ. Optional material settings
accumulate work from blows at 1.5 m/s or faster and overload from sustained
contact. Pressure damage starts above `yield_n` and reaches its maximum
rate at twice that force, breaking a fresh piece in `yield_seconds`.
The first step closing a gap is excluded from sustained force.
`crush_ratio` sets vehicle wear per unit of fracture work. Slower pushes
can break a fastener without consuming vehicle capacity.

The contact normal relative to the body selects the protected end, even
while sliding. Front damage consumes the guard before the engine and rear
damage consumes the bumper before the rear drive. The engine scales all
drive torque and the rear drive scales the rear axle's share. Rear capacities
default to the corresponding front capacities. **R** restores the spawn,
standing pieces, fatigue and loose objects together.

Inspect `editor.context` → [objects](agent-inspection.md) → `details`.
Compare each corner's gap, travel, load, spring and damper force with
the available grip and the current contact. Inspect `wheels[].surface`,
`grip_limit_n`, `lateral_n`, `longitudinal_n`, `slip_rad` and
`water_lift_fraction` for tyre response. Check `collision.surface.fatigue`
and `damage.press_force_n` during a push. `damage.last_impact` keeps the
normal, speed, impulse, energy split, end struck and number of released
bodies. `motion.rubble_delta_mps` measures the velocity change from contact
with moving pieces during the last update. Run
`cargo test --release -p genos-vehicles --lib road_motion` for
the stair restart, airborne contact, rebound and breakage regressions.

The [preview](../../../editor/src/vehicle.rs) moves three boxes with the
body and one cylinder with each wheel. These [moving occluders](../lighting/README.md#moving-occluders)
approximate the vehicle silhouette using the track, wheelbase and tyre radius.
Check the ground in side light while driving and inspect the cab for false
shadows. Reloading the scene or rebuilding its fixed geometry clears the preview.

Run `cargo test -p genos-vehicles road_motion` for steering, reverse, tyre
contact, ground changes and the terrain boundary. For a visual check, start
parked, press V, drive on a bend and press C. Check the dashboard sightline
and wheel contact. Park and use `scene.camera` to inspect the opposite side.
The editor now follows that pose after processing debug commands.

#### Vehicle equipment previews

Use `pose_groups` in the vehicle command to compare equipment on one
parked vehicle. Each group cycles independently. Press its key to advance
or hold Shift and press the key to step back. The chosen poses follow the
vehicle when driving. Use `hatch_open: true` with `hatch_degrees` to start
with the hatch open.

```json
{"pose_groups":[{"key":"key_n","start":0,"parts":[
  {"node":"seat","degrees_z":[0,90]},
  {"model":"case.glb","at":[0,0.95,0.6],"degrees_z":[null,0]}
]}]}
```

Use `degrees_z` on every part for hinges around the local Z axis or
`degrees_x` on every part for hinges around X. The default swing speed
is 180 degrees per second. A separate glTF model mounts at an XYZ offset
in body metres.
A null angle hides the part. Newly visible parts wait for the hinges to
finish. Each part needs the same number of poses within a group, at least
two. The zero-based `start` defaults to 0. Use distinct keyboard keys
that are free in the viewport. Missing nodes, invalid models, angles outside
±360°, repeated group keys and invalid steps fail the opening command.

For two positions that need a specific order, set `sequential` to true.
Each part needs two visible angles and a positive duration in `seconds`.
The parts swing in list order when opening and in reverse order when
closing. Pressing the key during travel reverses from the current angles.
A missing body node marked `optional` contributes no delay. At least
one part must be fitted. Set `while_driving` to true to keep the key
active for the driver in the editor and in a project preview.

```json
{"pose_groups":[{"key":"key_y","sequential":true,"while_driving":true,"parts":[
  {"node":"latch","optional":true,"degrees_x":[0,-60],"seconds":0.5},
  {"node":"cover","degrees_x":[0,-90],"seconds":1}
]}]}
```

Include `poses` in the vehicle's exposed fields to read each key, selected
step and current angles through `editor.context`. Reuse the step as `start`
for a headless `--drive` capture. Run
`cargo test -p genos-editor --lib vehicle::poses` to check
wraparound, reversal, visibility timing and invalid tracks.

Add a `clip` to a model to animate its named nodes independently of
the group. For example, this attachment mounts facing backwards and
spins its roller twice while lowering it one metre.

```json
{"model":"awning.glb","at":[0,1,0],"yaw_degrees":180,"degrees_z":[null,0],
 "clip":{"key":"key_left_bracket","seconds":1.4,"start":0,"nodes":{
   "roll":{"samples":[[0,0,0,0,1,1,1],[0,-1,0,-720,0.5,0.5,1]]},
   "sheet":{"show_from":0.5}
 }}}
```

Press the clip key to play or reverse from the current position.
Each instance needs its own key, distinct from the group keys. A hidden
attachment pauses and ignores input until it appears again. To test this,
hide a moving model, press its key, then refit it. In `editor.context`,
check that its entry under `poses[].clips` keeps its normalized `time` and
`target` while hidden and resumes toward that target when visible.

`seconds` must be positive. `start` sets the initial time from 0 to 1
and defaults to 0. Motion eases in and out. Supply at least two samples
evenly spaced along the eased `travel`. Each sample gives XYZ translation
in metres, rotation about Z in degrees and three positive scale factors
in attachment space. For visibility alone, use `show_from` to reveal
a node once travel reaches that fraction. Unknown node names fail to load.

These are local editor controls. The author supplies the poses and owns
the selected step. No state is replicated, predicted or rolled back.
The headless editor can restore a step without input. The preview does
not run on a game server. Accessories have no mass or collision hull.

#### Steering and suspension

The optional `steering` object sets `inner_degrees` and `lock_seconds`.
By default, releasing both keys returns at the current steering rate.
A short key press makes a small correction. Holding
the key reaches full lock at any speed. The input takes up to 30% longer
at speed. When opposite steering keys overlap, the latest press wins.
A reversal moves at a constant angular rate through centre until the
wheels reach the matching angle on the other side. Set `return_seconds` to override
the return time with a fixed value. The front wheels follow separate arcs.
Acceleration and cornering share the friction available at each wheel.
The original tyre model reserves
some force for steering. Compare Space and reverse input from 25 m/s with
`cargo test -p genos-editor --lib braking_at_full_lock`.

For a sprung vehicle, the optional `drivetrain` and `tyres` objects
take complete sets of values. Omit either object to use its defaults.

```json
{
  "drivetrain": {
    "low_torque_nm": 8700, "cruise_torque_nm": 6345, "shift_mps": 6,
    "forward_mps": 34, "reverse_mps": 9, "rear_share": 0.5
  },
  "tyres": {
    "reference_n": 7357.5, "saturation_n": 16500, "sensitivity": 0.13,
    "pavement": 1, "dirt": 1, "grass": 1, "peak_slip_rad": 0.12,
    "sliding_ratio": 0.85, "drainage_mm": 5, "pressure_kpa": 240,
    "wet_ratio": 0.82, "water_mm": 0
  }
}
```

Keyboard throttle and brake take 0.2 s for a full stroke in either direction.
Braking cuts drive immediately. Controller triggers and replay pressures
apply directly. For custom drivers, advance one `Pedals` per driver with
`Controls::drive_input` at each simulation tick.

The optional `drivetrain.reverse_torque_ratio` scales reverse road torque
before the power limit and defaults to 1. Wheel torque blends from low
to cruise up to `shift_mps`. Set both
`wheel_power_w` and `drag_area_m2` in `drivetrain` to cap torque at the
available wheel power and apply air resistance to the chassis. The drag area
is frontal area times drag coefficient. The model assumes still air at
1.225 kg/m³. Surface rolling resistance remains separate. Omitting both
fields retains the original speed-based braking force.

With suspension,
rolling tyres and surfaces, set both `front_bias` and `rear_bias` in
`drivetrain` to enable [axle differentials](../../../crates/physics/src/differential.rs).
Each ratio ranges from 1 (open) to 20. A ratio of 1.5 allows up to a 60/40
split in either direction. The centre uses `rear_share` at all speeds.
Wheel speeds and tyre reactions determine how much torque transfers.
The wheels can still spin. The wheels readout reports each shaft's signed
`axle_torque_nm` before tyre forces and brakes.

Omit both ratios for the legacy model. Below 4 m/s
the split moves toward the wheels carrying the load. At higher speeds
`rear_share` controls the rear fraction. Surface factors multiply the base
grip. Load sensitivity reduces the gain in grip as wheel load increases
towards saturation. The water film is uniform. Pressure, tread drainage
and speed determine the estimated loss of grip to water lift.

With no `surfaces` table, the [tyre contact model](../../../crates/vehicles/src/road_motion/traction.rs)
uses a curved rise in side force. Half of `peak_slip_rad` requests 75%
of peak force. Beyond the peak, the force falls toward `sliding_ratio`.
Slip angle also limits how much traction the motor can use. The contact
still has to fit both forces within the load-dependent friction circle.

A tyre takes distance to build or release force. The preview approximates
that distance as one radius at small slip, falling to half a radius near
the peak. Below 4 m/s it smoothly fades the previous force as the contact
slows. Since all wheels read the same initial body motion, loaded wheels
share the impulse needed to arrest sideways drift. This avoids repeatedly
correcting the same velocity near rest.

#### Rolling tyres

Supply a vehicle-level `surfaces` object to select [rotating wheels](../../../crates/physics/src/tyre/rolling.rs).
Use the same contact and suspension. The solver adds no ground queries.
Each [surface name](../terrain.md) needs a row with
`adhesion`, `engagement`, `firmness`, `rolling`, `sliding` and `moisture`.
Older profiles without a metal row use pavement for metal.
Firmness blends from tread engagement at zero to compound adhesion at one.
Rolling resistance applies torque opposing wheel spin. Moisture reduces
grip according to the tyre's wet ratio.

Keep the tyre load, pressure, drainage, wet ratio, sliding ratio and film fields.
Replace the three surface multipliers and `peak_slip_rad` with these settings.

| Tyre field | Meaning |
|---|---|
| `compound`, `tread` | Multipliers on adhesion and engagement respectively |
| `inertia_kg_m2` | Spin inertia of the wheel and tyre together |
| `rear_pressure_kpa` | Rear pressure for water lift. Front uses `pressure_kpa` |
| `relaxation_m` | Travel distance for side force to close 63% of the gap to its target at speed |
| `longitudinal_stiffness_per_n`, `cornering_stiffness_per_n` | Initial slopes per unit load against slip ratio and angle in radians |
| `peak_ratio`, `peak_angle_rad` | Slip ratio and angle at peak force |

Supply the slopes and peaks as pairs at reference and double reference load.
Read `tuning` to check inputs. In `wheels`, compare `surface`, `load_n`,
`wheel_rad_s`, `slip_ratio`, `slip_rad`, `grip_limit_n` and `grip_used`.
A locked wheel has zero spin and a slip ratio near −1 in forward travel.
The slip denominator has a 1 m/s floor. The test
`cargo test -p genos-editor --lib loose_gravel` covers spin, recovery,
braking and reverse.

[Off-road tyre tests](https://vtechworks.lib.vt.edu/bitstream/handle/10919/36129/Hopkins_BM_T_2009.pdf#page=86)
distinguish peak force from cornering stiffness. The
[SIMON calculation manual](https://manuals.edccorp.com/programs/SIMON/04-calculation-method/)
describes low-speed drift and jitter. The coefficients here are simulation
approximations. Run `cargo test -p genos-editor --lib traction_tests`
to check a 40 km/h bend, powered steering release, reverse braking, low-speed
drift, wet grip and high-speed breakaway on different surfaces.

Add a `suspension` object to the vehicle command or scene entry to enable
four sprung wheel stations. Omit it to fit the chassis directly to the road.
All rates refer to displacement at the wheel.

For moving loads, call `PreviewVehicle::set_loads(seconds, points)` each frame
before `drive`, `settle` or `present`. Pass an empty slice to unload. A
`VehicleLoadPoint` gives the supported mass in kg, the contact point
(`support`), the mass centre (`center`) and any extra contact force (`force_n`).
Positions use vehicle-local metres. Forces use local newtons, with negative
Y down. Split the mass over its contacts. Exclude gravity from the force.
Pass zero kg to `settle` if the points already include the whole payload.

The curb centre sets the static axle loads. Both axles use the same left
and right weight fractions. Each corner must carry more than its wheel mass.
The solver keeps the original spring preload and tyre reference radius.
Added mass changes the centre of gravity, inertia and wheel forces.
The `motion` readout includes `payload_kg`, total `mass_kg` and `local_cg_m`.
For externally supplied routes, the suspension solves vertical travel, pitch
and roll relative to the supplied road frame. It divides the required
horizontal force between the contacts in proportion to their normal loads.
Each force acts through the same roll centre as in a driven turn.

| Field | Meaning |
| --- | --- |
| `mass_kg` | Curb mass including all four wheels |
| `spring_n_m` | Spring rate per wheel in N/m |
| `front_spring_n_m` | Optional front override in N/m |
| `compression_ns_m`, `rebound_ns_m` | Damping in N·s/m on compression and extension |
| `bump_damping_ns_m` | Extra compression damping at the stop, rising quadratically from 60% travel |
| `bump_m`, `droop_m` | Upward and downward hub limits from loaded ride height |
| `anti_roll_nm_rad` | Front roll stiffness in N·m/rad and default for the rear |
| `rear_anti_roll_nm_rad` | Optional rear override. Use zero for a front bar only |
| `cg_forward_m`, `cg_right_m` | Curb centre offsets from the axle midpoint along −Z and +X. Both default to zero |
| `roll_arm_m`, `cg_height_m` | Roll inertia adjustment and centre of gravity height |
| `grip` | Tyre friction coefficient |

Add an optional `wheel` object inside `suspension` for independent vertical
wheel motion. Without it the tyre follows the road with no tyre flex or
unsprung mass. Specify rates and force limits at the wheel, after linkage leverage.

| Field | Meaning |
| --- | --- |
| `unsprung_kg` | Mass of one wheel assembly deducted from the sprung mass budget |
| `tyre_n_m` | Constant vertical stiffness of one tyre in N/m. Omit when using a curve |
| `tyre_curve` | Vertical tyre loads `loads_n` at equal deflection intervals `step_m` |
| `tyre_damping_ns_m` | Optional damping of tyre deflection in N·s/m, default zero |
| `front_friction_n`, `rear_friction_n` | Optional linkage friction per wheel in N, default zero |
| `relief_mps` | Maximum suspension speed used in the damper force calculation |
| `compression_limit_n`, `rebound_limit_n` | Positive force limits in N for each direction |

Specify one of `tyre_n_m` and `tyre_curve`. A curve starts at zero
deflection and zero load. Supply 2 to 17 strictly increasing loads in N.
For example, `{"step_m":0.02,"loads_n":[0,3000,9000,16000]}` gives
6,000 N at 30 mm of deflection. The solver interpolates linearly and
extends the final slope beyond the last sample. It inverts the same
curve at each curb load to preserve the authored ride height. Compare
`tyre_deflection_m` and `load_n` at rest, when damping contributes no force.

Linkage friction can hold the suspension still below the breakaway force.
During sliding it opposes travel alongside the damper. The wheel readout
reports `suspension_friction_n` separately. Include tyre damping when
modelling friction so that bounce can decay while the linkage holds.

Two optional heights, `front_roll_center_m` and `rear_roll_center_m`, set
the roll centres above the road at loaded ride height. Both default to
zero. Each height divided by half the track gives the outward contact
motion per unit of compression. This fixed slope approximates the
[roll centre](https://www.racecar-engineering.com/tech-explained/tech-explained-roll-centre/)
near the nominal pose. It does not model migration or camber gain.
The same slope moves the terrain sample and force arm with wheel travel,
projects the contact velocity and splits each tyre impulse between the
wheel and chassis. This preserves the tyre's work and the
total overturning moment while transferring some load through the links.

At rest each tyre supports its share of the curb weight. The spring supports
only the sprung share. The radius is the loaded radius so the initial tyre
deflection does not change the ride height. A tyre can unload completely.
Grip and ground reaction follow tyre load. The chassis receives spring,
damper, anti-roll and travel-stop forces. The model splits vertical momentum
only. Planar motion and yaw inertia use the whole vehicle. The chassis
inertia excludes the roll and pitch moments carried by independent wheel
vertical motion, up to the limit the equivalent box can represent.
The wheel model radius corresponds to the static load. If the model has
separate rim and tyre parts, set `wheel.rim_radius_m` to the outer radius
of the rigid rim. Parts with bounds that extend beyond this radius in
local Y or Z scale vertically around the hub as tyre deflection changes.
The hub and linkages follow suspension travel. The reported supported
hub height includes the change in tyre radius. Without this field the
renderer moves the whole rigid wheel and linkages to compensate for
tyre flex within the travel stops. Both modes use the same contact forces.
Inspect `wheels[].tyre_deflection_m` and
`wheel_vertical_mps` alongside `spring_n`, `damper_n` and `load_n` in the
vehicle readout. The two new measurements apply only to compliant wheels.

In `motion`, `airtime_s` measures the current interval with all four tyres
unloaded and the chassis upright. Both terrain and solid tread contacts
count. Landing resets the counter and records the interval in
`last_flight_s`. A single axle can unload with zero airtime. Inspect
`wheels[].loaded` to see which corners are carrying load.

Read `editor.context` → `camera.suspension` for steering angle, lateral
and longitudinal acceleration, heave and road-relative pitch and roll.
Positive roll lifts the right side. Positive pitch lifts the nose.
The `load_n` and `travel_m` arrays give front left, front right, rear
left and rear right values. Positive travel means compression.

For moving links, use mesh nodes named `suspension.<corner>.<part>`.
Each corner (`fl`, `fr`, `rl`, `rr`) uses five anchors. Place `hub` at the
outer joint, `arm` and `shaft` at their inner pivots, `coil` at the
upper spring seat and `seat` at the lower seat. The X positions set
the leverage. Test the real wheel transforms on a diagonal ledge with
`cargo test -p genos-editor --lib ride_tests`. A travel
readout alone missed a hub shifting sideways relative to the body.

### Move a prop in a terrain model

Open the terrain scene in the native editor. Leave Cells mode and click the prop
or select its numbered name in Find. Choose Move and drag an axis. Release
to save. Rotate, Scale and Undo use the same placement. Check the new position
with Inspect. Other copies keep the same mesh and their original transforms.

The gizmo updates the material draws and selection bounds during the drag.
The editor rebuilds the resident collision index on release. Large scenes
can pause during this step. See [eligible nodes](../terrain.md#editable-placements)
and [saved placement keys](../scene.md#editor-overrides).

Run `cargo test -p genos-editor-dock --test live terrain_child` to check
picking, dragging and undo. Run `cargo test -p genos-scene-program terrain_child_moves`
to check the picture's draw poses, bounds, collision and a fresh load from disk.

### What the editor saves

Release a slider, tuning row or gizmo to save the changed fields in the open `.scene` file. You can quit with the tool open. Closing with Done, X or Escape keeps your changes as one undo step. Before temporarily shows the values from when you opened the tool. Discard restores those values in the scene and on disk. Undo and redo also update the file.

The editor saves [field overrides](../scene.md#editor-overrides) on existing lights, solids, walls and the floor, plus transforms for editable terrain props and instance labels for placed models. Returning a field to its source value removes its override. The scene still inherits every untouched property from the source. Adding or removing objects, editing mesh assets and changing global preferences have separate lifecycles.

If the file cannot be written, the view keeps the change and shows **Scene changes unsaved**. Check `editor.context` for `save_error` or read stderr for the path and reason. Correct the file problem and make another adjustment in the same scene to retry before closing it.

Pointer input from `--press` or a `pointer` drive follows the same save path. Use a scratch scene for automated clicks. Scripted `preview` actions alone leave the file untouched.

### Capture a moving project preview

Implement `Preview::capture_time_ms` with the route's elapsed milliseconds.
Return `None` during staging. Pass `--capture-ms 1000,36000,120000` with
a positive `--frames` limit and the usual Play command. The editor saves
the first presented view at or after each target as `preview-001000.png`,
`preview-036000.png` and `preview-120000.png`. It writes the last view
to `editor.png` too and quits. The run fails if two targets fall in a
single frame or the limit arrives before the final target.

`preview_frame` records the editor frame number, project time and wall
time since launch just before drawing. Subtract successive wall times
to measure frame intervals. They include synchronous PNG writes and
tracing. `preview_capture` gives the requested and actual project time.
For a complete frame sequence use `--capture-frames` separately.

## Code

The crate is `crates/editor-dock`, package `genos-editor-dock`.

- `Editor::workspace()` and `Editor::new()` both open the full-window workspace. `Editor::open_demo` builds the headless fixture. The binary opens a catalogue scene through `Editor::open_scene`.
- `pick_ray` tests a wall as a box, a square solid as a box, a circle solid as a cylinder, and a light as a 0.25 m sphere.
- `Editor::inspect` and `Editor::drive` are the agent API. Both speak JSON. `inspect` includes `bill`. `drive` accepts `set_field`, `rename`, `reparent`, `pick`, `aim`, `gizmo`, and `open` (a bill row's label).
- `{"do":"select","kind":"...","name":"..."}` or `{"do":"select","kind":"...","id":"index:generation"}` selects an object (`kind` is floor, wall, solid, light or model). The existing `select` by handle index and generation, and `select_name`, still work. The MCP tool `select` runs the same drive live, so an agent can select a just-placed mesh and see the Open mesh button.
- `Editor::remember` and `Editor::restore` snapshot the selection, the debug page, and the frame.
- `debug/editor` (`genos-editor-debug`) runs the check with no window and writes `./genos-debug/editor/metrics.json`. `--out` overrides that directory. `GENOS_EDITOR_OUT` applies only when `--out` was omitted.

## Game use

Keep editor dependencies out of the game runtime. The editor calls `Scene::from_lists`, `set_parent`, `set_field`, `world_point`, and `world_matrix`.

### Preview project controls

A preview can return transient scene softness with `Preview::defocus` and listener filtering with
`Preview::muffle`. Both inputs range from zero to one and default to zero.
The editor and standalone host apply these values to the [scene](../renderer.md#transient-defocus)
and [project sound bank](../audio.md). A game that owns a separate audio stream sets its listener filter directly.

For a separate game executable, use [launch_game](../packaging.md#start-a-game-that-uses-play). It runs the project callback without the editor interface or MCP server.

A project's development binary can depend on `genos-editor` and call
`genos_editor::launch(Some(open))`. The regular editor calls `launch(None)`.
Both run the [same host](../../../editor/src/lib.rs) with the same command
line, scene directory, viewport and tools. The callback receives the
opening `LiveScene` and returns a boxed [Preview](../../../editor/src/preview.rs)
or a launch error. Check the scene name and required assets there.
An active vehicle drive and a project preview cannot share the controls.

For an editor that starts in edit mode, call
`genos_editor::launch_play(available, open)`. The editor evaluates
`available(&LiveScene)` each frame. Check the loaded entry and resident
scene data there. Do file access in a loading job started by `open`.
The toolbar offers **Play** in supported scenes and switches to **Stop**
during play. Play hides the lamp and sun icons, selection marks, panel
links, edit pulses and transform handles. Stop restores the editor view.
By default, right drag in the viewport supplies `Controls::look` in
radians, positive right and up. Click **Stop** to restore the saved
camera. Escape belongs to the project while the viewport has focus.
Release temporary objects in `Preview::leave`. A scene switch drops
the old world. Keep input, spawn rules and camera placement in the project.

Return `true` from `Preview::capture_mouse` for continuous mouse look in
Play and the standalone game. The window hides and locks the pointer
while it has focus. A project menu, full-screen overlay or pixel screen
releases it. In editor Play, press Escape while the pointer is locked
to stop and restore the saved camera. A project can return true from
`Preview::handles_escape` to receive that press instead. Its menu can
release the pointer so the player can click **Stop**. Use `Controls::sample`
to exercise the same project bindings with replayed device input.
Use `Controls::configured` for a gameplay frame with logical-to-physical
keyboard bindings and per-axis mouse multipliers. It uses the bound
WASD actions for movement and driving, leaving the controller axes unchanged.
Keep the original frame for fixed menu shortcuts and binding capture.
Use `Controls::configured_with_sticks` to supply left and right deadzones
and a right-stick look multiplier. It filters raw axes for this frame only,
then adds the independently scaled mouse and stick deltas.
Mouse buttons share the keyboard slot. Chain `Controls::with_controller`
with an independent button or left-stick direction for each action.
Use `Controls::prompt` for the active device label. Empty controller slots
fall back to the keyboard label. `Controls::driving` supplies the same
steering, throttle and brake values for local driving and network input.

A project can return true from `Preview::exit_requested` after a menu
action. The standalone player closes through its normal window shutdown
path. In the editor this stops Play and leaves the editor open. Both
call `Preview::leave` so the project can finish recording and disconnect.

Play and the standalone player read project preferences after each update.
`Preview::material_anisotropy` selects 4, 8 or 16 samples. Returning
`None` or an unsupported value uses the launch setting from the command
line or `materials.txt`. `Preview::fxaa` overrides the current view's edge
filter. Return `None` to use the view default. Ending Play restores the
editor's display settings. The project owns persistence.

`Preview::environment_gain` sets the [environment audio](../audio.md#vehicle-and-environment-playback)
level from 0 to 1. It defaults to 1. The project applies its own gain to
any streams it owns. To check live renderer values and restoration, run
`cargo test -p genos-editor --lib project_graphics_apply_live -- --ignored`
on a machine with Vulkan.

Return a [`ScopeView`](../scopes.md#game-use) from `Preview::scope` while
the player aims through an optic. Keep the camera at its base field of
view. Return `None` when the player lowers the weapon. Play and the
standalone game hide the lens for menus, interactive overlays, full
pixel screens and separate worlds. Run
`cargo test -p genos-editor --lib project_scope_follows -- --ignored`
with Vulkan to check the renderer state during aim, pause and Stop.

Return a `PlayMenu` from `Preview::menu` for a list of project actions.
The panel shows the title and status even when the list is empty.
An enabled row sends its zero-based index to `Controls::menu_choice` once
per click. The project handles key presses and decides when to close
the menu. Return `None` to hide it.

Return `ScreenQuad` values from `Preview::overlay_quads` to draw a HUD in
Play and in the standalone game. Leave `has_overlay` false to keep mouse
look, the menu and the editor toolbar. Return true for an interface that
takes over input. A full pixel screen replaces both kinds of overlay.

Return a full window of opaque BGRA8 pixels from `Preview::screen` to
replace the world and dock during Play. Use `Controls::screen` for the
current window size, pointer position, left button and wheel. The dock
ignores clicks until the project returns `None`. Sound, scene updates
and project controls continue. The screenshot command captures the
project screen while it is visible.

Use `PreviewVehicle::spawn` with the terrain vehicle settings, model
directory, eye position and yaw. It returns a parked vehicle or an
error that leaves the scene intact. Pass the other vehicles’ hulls to
`drive` each frame and forward `drive_sound` through the preview.
Call `park` on exit. In `leave`, call `remove` in reverse spawn order
before removing models you loaded earlier. The `project_vehicle` test
checks that a failed spawn and a full teardown restore the world.

For a parked vehicle, call `settle` each frame with elapsed seconds,
the supported mass in kg and the contact point in vehicle coordinates.
A nonzero load requires suspension. Each tick applies the weight at that
point. Inspect `body()` for the resulting pitch, roll and height. Pass
zero kg to release the load. The load applies only during `settle`.
`present` resets the local suspension to the supplied pose.

Call `set_hatch_opening` before placement to set a fraction of
`hatch_degrees`, from 0 (closed) to 1 (open). Read the fraction with
`hatch_opening()`. A driver can press **H** to reverse the hatch.
The setter rejects a missing hatch or a fraction outside the range.

Use `equipment_step(key)` to check for a fitted hatch or pose group and
read its target step. Pass its logical key to `cycle_equipment(key)` to
advance one step. Call `advance_parked_equipment(live, seconds)` each frame
on parked vehicles to finish the motion. Skip this call when a driver or
an animation already controls the hinges.

For automation check `camera.play_available` in `editor.context`, drive
`{"do":"command","id":"play"}`, then send the same command with id
`stop`. Verify the original camera and the absence of transient objects
after a second cycle. See [native actors](../asset-loading.md) for
animated previews.

A project can implement `Preview::motorboat` to supply one motor, propeller
and bow for the [project audio bank](../audio.md#project-audio-banks).
Use the camera's coordinates for all three sources. A simulation with a
separate physics origin must translate the positions into world metres.
The default returns no boat. The editor polls the sources after the preview
update and uses the live water clock and wake state.

Use `PreviewModel::load` once for a rigid model in the terrain world and
`place` each update to move its meshes and culling bounds together.
`Controls` supplies elapsed seconds capped at 0.1 per frame, movement
axes and keyboard presses and holds. The simulation can keep running
with neutral input during text entry, Control shortcuts or loss of focus.
Return the camera eye in world metres, yaw and pitch in radians and a
short control hint. In an immediate preview, Escape calls `leave` and releases the viewport.
Models stay at their last pose for inspection. Changing scenes discards
the preview with the old world.

Check `camera.mode` in `editor.context` for `preview`. Implement
`Preview::exposed` to report project motion, contacts or other selected
fields alongside the editor's objects. Keep game rules and simulation
tests in the project. Run `cargo test -p genos-editor --lib preview::tests`
to check held movement, single presses and muted controls.

## Limits

A viewport pick uses the inverse of the object's world matrix, so a parent's translation, rotation, and scale apply. The floor is not a target. A singular world matrix is not a target. A light's sphere is 0.25 m in local space before that matrix.

An agent's `set_field` calls `Scene::set_field`. The editor step stores the bits and writes them back on undo and redo, including after delete and undo have spawned a new generation. The editor does not call `Scene::undo` for that step. A freed generation leaves its patch on the scene ring, and that patch blocks older scene patches.





**The hold switch.** Hold in Settings (command `hold`) queues MCP scene edits for every open scene. The editor keeps each command with its original scene and client, even if the view changes. Releasing Hold runs the commands in order and checks any supplied revision at that point. Loading a replacement scene cancels held commands. `inspect` shows `hold` and `held`.

**The note and the ring.** After an agent's MCP edit lands, one line under the viewport says what changed (`an agent moved Solid 1`, `an agent changed 3 objects`, with `in b` for an unviewed scene), and a ring marks each object that is still there for about 45 frames. `inspect` shows `note` and `pulse`.

**Many scenes.** The editor views one scene and holds the others (`Editor::add_scene`), each with its own undo, redo, selection and tuning sessions. `{"do":"scene_view","name":"b"}` puts one in view; the scene that was in view keeps its undo. A `set_field`, `rename`, `reparent` or `tune_*` drive that carries `"scene":"b"` edits that scene while the view stays put, so the viewed scene's picture does not change. A scene an agent changed is marked `changed` in `inspect` under `scenes` until it is viewed. Once a second scene is open the editor owns the scene names. The Debug panel's scene dropdown lists the open scenes first (the viewed one selected, a `*` on any an agent changed) and the catalog after them; picking an open scene views it. The agent scene tools (`list_entities`, `get_entity`, `set_transform`, `set_material`, `spawn`, `delete`, `undo`) take an optional `scene`: an open scene by name, the viewed scene when left out. The editor routes requests for every open scene through `editor/src/documents.rs`. Each document has a revision that follows it across view changes. A client can supply `expected_revision` to reject stale writes. The tools' `undo` asks the editor to reverse the latest agent batch in that scene and rejects a batch owned by a different client. The tools' `undo_steps` counts agent batches in the change record. `Scene` keeps no undo of its own. The editor saves human adjustments only on the viewed catalogue scene. The other tools (lighting, mesh) still act on the viewed scene only.

**Live tuning.** An agent opens a session on values it names (`tune_open` with `values` of `object` and `field`, for a light, a solid, a wall or the floor). Each value is snapshotted. `tune_set` changes one live; the picture follows on the next frame and each change is a recorded change with its author. `tune_lock` folds the session into one recorded change, so one undo reverses all of it. `tune_discard` writes the originals back and drops the session's changes from the record, so the scene is as it was. `inspect` lists open sessions under `tuning`, each value with its original, its current text and who last changed it (`you` or `an agent`). `Editor::tune_open`, `tune_set`, `tune_lock` and `tune_discard` are the same calls for a person's panel. The tuning panel is the top of the selection panel: a `Tune` row, one row per value (`field`, then `object: current was original`), then `Lock in` and `Discard`. Drag a number row left or right (0.02 per pixel) to change it as you; a click on `Lock in` or `Discard` ends the session. Each completed pointer drag saves the field immediately. Lock in folds the history, and Discard saves the opening values again. The session itself ends when the document closes.

**The change record.** Every change is one entry with its author: you (the pointer and keys, and a scripted `pointer`) or an agent (any other `drive`). One `drive` call is one agent batch. Ctrl+Z (`undo`) undoes your last change and skips an agent's. Ctrl+Alt+Z (`undo_agent`) undoes the agent's last batch as one step. Through `drive`, `undo` and `redo` act as the agent and touch only its own batches. An undo that would write over a later change to the same property is refused, and the message names that change and its author. Undo writes stored values, not `Scene::undo`, because the scene's ring is a stack. The record keeps 4096 changes. `inspect` lists the newest 32 under `changes`. A change an agent makes straight through MCP (`set_transform`, `set_material`, ...) reaches the editor as a whole scene; the editor compares it with the scene it had and records each pose or colour that differs as one agent batch, so Ctrl+Z skips it and "undo agent" reverses it. A birth or a death made that way is recorded too (as `add` and `delete`).

Rename, duplicate, delete, and a reparent of an object that already has a parent are one editor step. Duplicate copies that object and leaves its children on the original. A reparent that would cycle is refused and pushes no step. Giving a parent to a root is not an undo step: `set_parent` can add the link, and the scene crate keeps the component store private, so the editor cannot clear the link.

Find searches project files. Agents can query the folder tree with [editor_asset_tree](../asset-browser.md#agent-folder-queries). See the [asset preview plan](asset-previews.md) for thumbnails and viewer access. Play and stop, box select and the console are later stages. The debug binary has no world picture, so it writes metrics and not a screenshot; `genos-editor --frames` writes the picture. Gizmo triangles are not drawn: the strokes are. The renderer draws a solid or a wall with the full world rotation and per-axis `LocalTransform.scale`. Geometry size, height, and half extents stay the authored base; a scale gizmo writes `LocalTransform.scale`. Shadows and GI still use only yaw about +Y (`GpuOcc`, the occupancy grid, and the lighting shaders are unchanged).

## Decisions

ADR 0045 keeps the shell on `genos-ui`. ADR 0047 (proposed, on the design branch) puts new editor code in an editor crate. This crate is that place. The Settings controls use workspace paint, text and pointer targets. `cargo test -p genos-editor --test debug_pages` checks the FPS shortcut against live values in both directions, scene choice, sliders and page coverage. The lighting program keeps its own menu.

## Networking

- Replicated state: none. The editor edits a scene on its machine.
- Authority: the editor process, for the scene it has open.
- Prediction / rollback: none. Undo is local history of field bits, names, births, deaths, and reparents of an object that already had a parent. A root that gains a parent is not on that history. Remember and restore are a local snapshot.
- Determinism: the same `drive` text on the same scene writes the same `inspect` text.
- Headless server: a server links no editor crate. `genos-editor-debug --check` draws no window.

## Startup

The editor builds the controls for the opening scene and presents them
with a viewport status message before compiling the lighting pipelines.
This first picture is static. Input and MCP become available as the editor
finishes initialization. The window continues answering compositor pings
during compilation. The opening picture consumes no frame from `--frames`
and advances no simulation or camera history.

For startup measurements launch the release editor with the same scene,
resolution, compositor and GPU. Record the [pipeline cache](../debugging.md)
hit or miss and compare `genos-startup editor renderer ready` and
`genos-startup editor first scene` on stderr. Both times start at editor
initialization. The latter includes any pipelines requested on first draw.
The `first present (dock)` line measures the presentation operation alone.
Use compositor timestamps to measure time to the first visible controls. Check the first
visible panels on the compositor because the final PNG only shows the
completed frame.

## Session logs

After an unexpected exit on Linux, check the newest file under
`./genos-debug/editor/sessions/` in the launch directory. With `--out DIR`,
check `DIR/sessions/`. Each launch prints the log path to stderr before
the scene opens. The editor keeps the terminal output and copies stderr
to `editor-<Unix milliseconds>-<PID>.log`.

The header identifies the opening scene, start time and process.
The last line gives elapsed milliseconds and the exit code for a normal
return or a reported error. A forced stop can leave the last messages
and exit code missing. If the editor cannot write the log, it reports
the problem on stderr and continues.

At 4 MiB the editor keeps the header and the latest 2 MiB, then resumes
the log. At startup it removes session logs older than 30 days or outside
the 20 most recently modified logs. It skips locked files.

Run `cargo test -p genos-editor --test session_log` to check separate
failed launches, terminal output, retention and a blocked log directory.

## Probes

Run `cargo run -p genos-editor-debug -- --check` to pin a light, open Inspect, check that the picker replaces the controls in place, choose a color and dismiss the picker before going back at the same position, exercise Find, check registration and exclusive claims, verify recording status, add and remove a bound control, discard a height preview, replay a lamp move and undo on the original scene, replace a contained detail mark and read both grids from `editor.context`, and verify that Settings overlays the full viewport. The resulting `metrics.json` includes the final `workspace`. Inspect the live panel, visible results, distances, request snapshots and preview fields through `editor.context`.

Closing a lamp tool used to undo the adjustment. `cargo test -p genos-editor-dock --test workspace` checks actual slider releases, X, Escape, Before, Discard and save failures. `cargo test -p genos-scene-program scene_edits_survive` reloads a scratch file through the catalogue and checks the lamp color and solid position, a failed save and a return to the defaults.

The camera used to orbit every time the author turned. Speed depended on
zoom. `cargo test -p genos-editor-dock --test walk --test lamps` checks free
turns, focus and release, wheel travel, slopes, terrain edges, changes to
the terrain under a stationary camera and 0.25 m/s movement at 40 km.
`cargo test -p genos-editor --lib navigation_tests` checks
both keyboard layouts, the speed modifiers and `G` in Find and the viewport.
In `editor.context`, read `camera.mode`, `eye`, `target`, `speed_mps` and
its alias `walk_mps`. When `camera.terrain_y` is null, the editor has no
terrain sample at the eye. Walk requires a sample to start. In Walk,
`camera.eye[1]` stays 1.7 m above `camera.terrain_y` while terrain is available.

Use these repeatable `--drive` commands for screen checks.

| Command | Result |
| --- | --- |
| `{"do":"camera","speed_mps":128}` | Set the speed for this session without moving the camera. |
| `{"do":"camera","mode":"walk","speed_mps":20}` | Follow terrain at 20 m/s. Omit `speed_mps` to keep the last Walk speed. |
| `{"do":"camera","mode":"free"}` | Resume flight at the last Free speed. |
| `{"do":"focus"}` and `{"do":"unfocus"}` | Orbit the selection or resume free movement. |
| `{"do":"workspace","panel":"find"}` | Open a panel. Other values are `viewport`, `inspect`, `move`, `ask`, `cells` and `settings`. |
| `{"do":"cells"}` | Open **Cells**. `mark` takes `[x, z]` cell indices, `at` takes world metres, and `clear` removes every mark. Set `grid` to `regional` or `detail` before marking. |
| `{"do":"cells","group":"show","name":"West road"}` | Show a saved overlay or use `hide` to remove it. Neither changes the selection. |
| `{"do":"cells","group":"description","name":"West road","to":"Orchards"}` | Save the description. For elevations use `"group":"elevation","to":"-40 1200"`. Empty text clears the field. |
| `{"do":"cells","group":"save","name":"West road"}` | Save the marks. Use `recall`, `update` or `rename` with the same name. For `rename`, supply `to` with the new name. |
| `{"do":"cells","show_grid":true}` | Show the regional grid. Use false to hide it. |
| `{"do":"cells","group":"parent","name":"West road","to":"Valley"}` | Nest a saved group or detach with an empty string. |
| `{"do":"cells","group":"note","name":"West road","to":"Preserve the mill"}` | Set the group's note for the one marked detail cell. |
| `{"do":"cells","group":"delete","name":"West road","confirm":true}` | Delete one group after confirmation. |
| `{"do":"find","query":"light","nearest":true,"radius":10}` | Filter the open scene by metres. Omit `radius` for all distances. |
| `{"do":"find","scope":"assets","query":"wood","choose":0}` | Inspect the first project match. Omit the zero-based `choose` to leave the list open. |
| `{"do":"ask","text":"Adjust the height"}` | Queue a request for the current subject. |
| `{"do":"ui","action":"apply","patch":{"components":{"lamp":{"bind":"editor.light_settings","label":"Lamp"}}}}` | Show a [custom control](workspace-ui.md) for a selected light in this session. |
| `{"do":"tool",…}` | Register an [editor.tool](agent-inspection.md#contextual-tools) payload. |
| `{"do":"open","label":"Light settings"}` | Open the standalone light preview for an agent. Use the preview actions to adjust, compare or discard. |
| `{"do":"preview","action":"open","name":"Lamp tone"}` | Open a matching tool. Use `set` with `field` and numeric `value`, `before`, `after`, `this`, `all`, `pin` with a boolean `value`, `keep` or `discard`. |

Pinning a light used to open its sliders automatically, and opening Inspect could move the card to the opposite side of the scene. `cargo test -p genos-editor-dock --lib workspace::pins` checks that pinning preserves the page, Back retraces the path, and resizing moves only the axes that run out of room. It also checks dragging, camera motion, independent scrolling and light adjustments, and inline renaming. `cargo test -p genos-editor-dock --lib workspace::` adds the toolbar composer and walkthrough timing. `editor.context` reports `pinned_panels`, `renaming` and `toolbar_ask` alongside the active panel.

`cargo test -p genos-editor-dock --test workspace` checks actual clicks, typing, focus, moving, undo and preview controls. `cargo test -p genos-editor-dock finder::` checks 2,048 matches, stable ties, transformed children and unused assets. A held scene edit used to drop the active preview before release. `cargo test -p genos-editor-dock held_changes_leave_the_preview` checks that release applies the queued edit and keeps discarded fields out of it.

In the GPU viewer, opening a native file reports import issues immediately. Request the full authoring report by opening Checks or sending `editor.viewer` with `{"do":"viewer_view","checks":true}`. Poll `editor.viewer` until `checks_status` is `ready` before judging the `checks` rows. A `deferred` value means validation has not started, `pending` means queued or running and `error` includes `checks_error`. Close and reopen Checks to retry. A closed or replaced document discards a late result. Software snapshots retain synchronous validation.

For performance comparisons use the [native load probes](../asset-loading.md#native-mesh-loading-in-the-scene-runner) alongside the interactive test.

To reproduce an interactive mesh load, open Find → Assets, search for `dressed_cage`, inspect the result and click **Open in viewer**. Watch `editor.viewer` while the mesh loads. A direct file drive waits for completion and skips the browser. Run `cargo test -p genos-editor --test dressed_soldier_viewer a_saved_mesh_opens` to check loading from the drawer and `cargo test -p genos-scene-program --features mesh the_limits_panel_keeps_drawing` to check that a hidden Limits tab cannot stall the frame.

A private Weston session with the default headless renderer can reject hardware presentation. On the RTX 4070, `weston --backend=headless --renderer=gl` in a private runtime directory exposed the buffer formats the driver needed. Verify the GPU in the log. Keep the same driver for before and after measurements and distinguish the first visible frame from the editor's launch time.

| Failure | What it means | Probe |
|---|---|---|
| Stale selection | A handle is not in the open scene | `drive` `select` returns an error and `inspect` field `stale_rejects` increments |
| Panel and agent disagree | The painted rows differ from `bill` | one description builds both; `tests/selection.rs` reads `bill` and clicks the painted row |
| Lost frame | Frame selection did not take the world position | `inspect` field `frame` after `frame_selection` |
| Settings replaces the scene | A legacy layout path resumed | `genos-editor-debug --check` rejects the retired `dock` route and verifies Settings keeps all 1280 × 720 viewport pixels |
| Layout overflow | A tab or a menu label wraps or becomes a sentence | `check_tabs` and `check_commands` |
| Lost snapshot | Restore did not put the selection back | `remember`, then `restore`; `inspect` matches |
| Pick misses a scaled child | A parent's scale was left out of the ray | `pick_ray` on a child under a parent of scale 2: hit at 0.75 m from the centre, miss at 1.5 m |
| Field undo lost after delete | A new generation left the old bits unrestored | `set_field`, `delete`, `undo`, `undo`; `inspect` field `x_bits` matches the value from before the edit. A live handle undoes through `Scene::undo` |
| Root gained a parent | That link is not on the undo ring | `reparent` of a root; `inspect` field `undo_len` stays 0 and `undo` returns an empty ring |
| Duplicate took the children | The copy became the parent of the live children | `duplicate` on a parent; the original's child stays at depth 1 under the original |
| Boundary | A crate under `crates/` that is not an editor crate names one | `a_runtime_crate_does_not_depend_on_an_editor_crate` reads `cargo metadata` |

## Lamps, the sun and the camera

The old Light settings shortcut took a second path to the same lamp. `cargo test -p genos-editor-dock --test workspace light_settings_are_built_in` checks that Inspect offers the right controls for each mode, saves a change and retains the agent preview after reload. `cargo test -p genos-editor-dock --test lamps inspect_shows_the_sun` checks that adjusting Warmth leaves the sun direction and other lights alone. The [inspector tests](workspace-ui.md#verification) cover layout overrides and picker gestures.

- Each point lamp is a bulb icon in the viewport and each sun an icon with a ray arrow (in the top right corner when its place is off screen). A click within 16 px picks it; Settings → Sun, the `select_sun` drive and `select_name` pick the sun with no click.
- A selected sun opens a tuning session with Azimuth, Altitude, Time, Latitude, Day and Clock rows. Drag a row, or set it with `tune_set` / `set_field`.
- **Sun clock.** `Scene.sun_clock` (latitude, day of year, follow) and `lighting.time_of_day` place the sun with a simple solar model (`genos_scene::solar_angles`; azimuth 0 is -Z, growing toward +X). Setting the time of day, or the latitude or day while the sun follows, writes the sun's azimuth and elevation in the same recorded change, so undo and discard are exact. Writing an angle by hand detaches the sun (`follow_clock` 0) until the time of day is set again. Ambient and sky keep reading `lighting.time_of_day` only. The first sun carries scene overrides for the clock.
