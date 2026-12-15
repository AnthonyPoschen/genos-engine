# What belongs in Settings

Proposal for the next editor pass. The [current workspace](README.md#the-window)
keeps the existing actions reachable while their new homes are designed.

A default setting should answer a question someone has about using the editor
across projects. The remaining question for each item is where the person
already looks when they need it.

| Current item | Proposed home | Why |
| --- | --- | --- |
| FPS counter | Keep the switch first in Settings | A quick performance check should take one click after opening Settings. The counter stays in view when the menu closes. |
| Scene | Click the current scene name | Choose a scene from the name that is already visible. Put checkpoints and saved views there. Keep the lighting preset and sky with that scene's environment. |
| Rendering | Viewport display options for preview-only changes. Scene environment for saved changes | Show the save scope before enabling an effect. Hide project-specific effects until the project requests them. |
| Performance | Expand from the visible FPS counter | Show frame time, refresh rate and diagnostics while investigating performance. Offer the same controls through Find for keyboard access. |
| Joint limits | Inspect a rigged mesh | The person needs the active skeleton, bone and pose to make this decision. |
| Meshes | Find → Assets and a selected model's source | Browse and preview assets from one place. Keep the current shortcut until the [preview workflow](asset-previews.md) covers open and saved documents. |
| Changes | A history action in the toolbar and the last change in Ask | Undo, redo and undoing an agent batch act on the current session. Put Hold and Resume beside the agent's status. |
| Sun | Select the sun icon or use Find | The same Inspect and light controls work for the sun. A separate global shortcut is redundant. |
| Agent additions | [Configured settings rows](workspace-ui.md#add-a-settings-row) | Show only controls applicable to the current project, scene or selection. A system preference follows one person. A project control travels with the game. |

Keep each route available until a person can both find and use its replacement.
Verify the empty scene, a large asset library, a busy agent queue and a project
with no mesh documents. Check discovery, keyboard access and return to the
previous selection for each action moved.

## Editor controls and navigation

This is planned work. Today right drag orbits a target, the wheel changes
its distance and the arrow keys move the target. Shift with Up or Down moves
vertically. [Walk speed](../../../crates/editor-dock/src/window/camera.rs)
depends on orbit distance, which explains the slowdown after zooming in.

1. Add **Editor controls** to Settings. Show a searchable list of actions,
   current bindings and where they apply. Support capture, clear, conflict
   detection and reset per action. Escape cancels capture. Persist personal
   bindings in the system layer. Show their origin when another layer
   supplies a value.
2. Offer **Orbit** for inspection and **Free look** for travel. In free look,
   right drag rotates around the eye. Movement speed uses world units per
   second independently of orbit distance. Preserve eye position and look
   direction when switching. Frame selection returns to a predictable pivot.
3. Offer WASD, IJKL and the existing arrows as configurable starting points.
   Keep movement limited to navigation so W can still select Move outside
   it. Typing in Find, Ask or a name field takes priority. Cancel movement on
   focus loss and avoid replaying held shortcuts on return.
4. Separate **Open Ask** from an optional **Hold to talk** binding. A
   deliberate local press starts recording, shows the active microphone
   and captures the current view and pins. Release stops for review.
   Sending remains a separate action. Losing focus cancels capture.

Check equal movement over one second at near and far zoom, a stationary eye
during free look, the original orbit pivot on return, both keyboard presets,
remapping across restart and conflicts with text input. Check focus changes,
key repeat and the microphone indicator before enabling voice shortcuts.
