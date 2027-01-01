# Window

The window owns the Wayland seat. It presents one surface. It reports focus, size, pointer lock, and fullscreen to the frame.

## Goal

A game window opens, takes focus, and gives the runtime a surface. A widget can follow resize and focus. A game can lock the pointer while the player looks, and can release it for a pause menu.

## Intent

The frame pulls state. `Window::pump` reads the compositor, then tells subscribers what changed. When no events are queued, `Window::pump` returns at once. A listener runs inside `pump`. A listener must not call `pump`.

The window does not lock the pointer when it opens. A click does not lock the pointer. The frame calls `set_pointer_capture` when it accepts the click.

The compositor pings a mapped window (`xdg_wm_base.ping`). The answer is sent only while `Window::pump` or the seat dispatch reads the socket. Omarchy treats a missed ping as "Application not responding". The frame keeps the gap between dispatches inside 100 ms. `StallMeter` records the longest gap. The scene stores it as `EventLoopSettings.longest_stall_ms`.

A scene file is read on a worker once the window is mapped. The frame draws a small loading picture and keeps pumping. Device waits, pipeline compiles, and copies larger than a megabyte run on the frame thread while a side thread dispatches the seat. That side thread stops before the next present or `pump`. Quit runs the app lifecycle below. A scene that is leaving is dropped on `genos-retire`, not on the frame thread. The current scene is not dropped on the way out.

`lock_cursor` hides the cursor and confines it. `unlock_cursor` shows the cursor and lets it leave. Escape is a game action. The window does not bind Escape itself.

Captured mouse movement keeps fractional counts through the frame pump.
Wayland uses unaccelerated relative motion. X11 uses the raw XI2 values.
Win32 uses raw relative counts. Cocoa keeps fractional event deltas at the view scale.
The editor preview and standalone game turn once per 10,000 counts at default sensitivity.
They apply each frame's motion once, without a time factor.
Run `cargo test -p genos-window --test wayland_focus` on Linux to replay both native input paths.

`set_mode` asks for `WindowMode::Fullscreen` or `WindowMode::Windowed`. `WindowEvent::ModeChanged` arrives on a later pump, after the compositor applies the mode.

`Window::open` is the player window. The class is `genos`. The title is `Genos`. The compositor can focus it and tile it. The open attaches an opaque buffer before the first Vulkan present, so the toplevel is mapped and a close request is delivered before the first frame.

`Window::open_proof` is the check window. The class is `genos-camera`. The title is `Genos Engine`. The Hyprland rule for that class floats the window and refuses focus. Checks pass `--proof` so they use this window. `make run` does not pass `--proof`.

`Window::open_proof_on` and `Window::open_named_on` take a Wayland display name. `None` connects to the session compositor. A verdict script sets the child `WAYLAND_DISPLAY` to the requested display. It passes `--display` only when that binary's help lists the flag. An older binary places the window from the environment. An empty name is refused.

On Wayland, the keyboard and the mouse act while the window has focus. On Win32, Cocoa, and X11 the same keys are written as evdev codes while the window has focus. Win32 takes the code from the set-1 scan code, so left and right shift, ctrl, and alt stay distinct. Cocoa uses the key code and the per-side modifier flags. X11 keycodes are the evdev code plus 8, so those modifiers stay distinct too. Focus loss clears the keys. On Win32 it also calls `ClipCursor(NULL)` and balances `ShowCursor`. On X11 it ungrabs the pointer and shows the cursor. If capture was still wanted, the next focus grabs again. A minimized window sets `Frame.minimized` and the frame loop skips the draw. `Window::write_devices` sends that gated state, plus the right and middle buttons and the touch samples, through `InputSystem::write_window`. A pump keeps a finger's down and its lift. A move does not replace that down. A full log drops a move before it drops a lift. Fingers still down and missing from that log are copied as moves. The window does not own an action map and does not recognize gestures. Gamepads do not use the window. XInput and GameController are read by the input system.

A Win32 open prints `genos-window: backend=win32 dpi=<n> client=<w>x<h>`. `dpi=legacy` means `SetProcessDpiAwarenessContext` was missing and `SetProcessDPIAware` was used. A Cocoa open prints `genos-window: backend=metal scale=<n> client=<w>x<h>`. An X11 open prints `genos-window: backend=x11 client=<w>x<h>`. `CreateWindow failed`, `RegisterClass failed`, `raw mouse failed`, `XOpenDisplay failed`, `XCreateWindow failed`, `XInput2 is missing`, `XInput2 select failed`, `pointer capture failed`, and `monitor info failed` name those open and capture failures. The Rust errors are `Win32 window failed to open`, `Cocoa window failed to open`, and `Wayland and X11 windows failed to open`. A Cocoa open that is not on the main thread prints `Cocoa open is not on the main thread`.

On Wayland the keyboard listener clears held keys on focus loss and replaces
them with the compositor's held keys on entry. Previously, releasing Ctrl or
Shift in another window could make a plain editor click add a second object.
`cargo test -p genos-window --test wayland_focus` replays those callbacks
with released and held modifiers. `cargo test -p genos-editor-dock --lib
clicking_another_light` checks that clicking another lamp switches focus
and leaves each pinned panel independent.

## Code

The crate is `crates/window`, package `genos-window`.

- `Window`, `Frame`, and `FocusGate` are in `src/lib.rs`.
- `WindowEvent` and `WindowMode` are in `src/events.rs`.
- The app lifecycle is in `src/lifecycle.rs`.
- The Wayland seat, the pointer lock, and fullscreen are in `src/wayland_shim.c`.
- The Win32 window, DPI awareness, pointer clip, and fullscreen are in `src/win32_shim.c`. `display` is the `HINSTANCE`. `surface` is the `HWND`.
- The Cocoa window, the `CAMetalLayer`, and pointer capture are in `src/cocoa_shim.m`. `display` and `surface` are both the layer. The content size in points is the requested pixels divided by `backingScaleFactor`. Touch samples come from gesture and direct-touch events. The smoke binary is `tests/cocoa_smoke.rs` with no libtest harness, so its `main` is the process main thread.
- The X11 window, the pointer grab, and `XI_RawMotion` are in `src/x11_shim.c`. `linux_dispatch.c` opens it for an X11 session, and after a failed `WAYLAND_DISPLAY` connect. `display` is `Display *`. `surface` is the window id. The renderer creates `VK_KHR_xlib_surface`. With XInput2, buttons and motion come from XI events. A touch the server emulates as button 1 is ignored, and so is emulated motion. Emulated buttons 4 through 7 are the legacy wheel notches and are kept. Grabbed motion keeps the fractional pixel. Touch selects require XI 2.2. `XSync` runs after the map.
- The touch log is in `src/touch_log.c`. Eight samples is the cap. A down stays when a move arrives in the same pump, and a lift is stored after it. A lift wins a slot over a move.

The [project window](project-server.md#open-a-window-and-play) accepts
an explicit compositor through `Window::open_named_on` or an explicit
X11 display through `Window::open_named_x11`. Neither changes the
process environment. A lost display requests window closure. The worker
can continue serving headless clients after the window drops.

## App lifecycle

`Lifecycle` owns the window and the device. Safe code cannot move either out. Shutdown is a state machine on the event thread: stop producers, drain the GPU, destroy resources, unmap, then exit. `Window::pump` runs before each step, so `xdg_wm_base.ping` is answered while the window is mapped.

Producers are polled. A script thread is joined only when it has already finished. A thread that is still running is detached at once. Waiting out a join holds quit past the seat budget, and joining a worker blocked on the frame thread deadlocks. The MCP listener is dropped in that same step. Its accept thread is idle, so the join is short.

The GPU drain does not call `vkDeviceWaitIdle`. One empty submit on the graphics queue, and one on the compute queue when that queue is distinct, is ordered after the last present. The machine polls those fences, the frame fences that have a submit in flight, the transfer fence when a copy is in flight, and the lighting world fence when a world submit is in flight. Each poll is one pump apart. A reset fence with no submit is not polled. The drain gives up after 48 ms and destruction continues. Destruction is a yield, then the lighting resources, the swapchain, the images and pipelines, and the surface. The player binaries call `release_driver_on_process_exit` at startup, so the lifecycle drop before process exit does not call `vkDestroyDevice` or `vkDestroyInstance`. `Lifecycle::quit` skips them too. `--lifecycle-full-destroy` (`GENOS_LIFECYCLE_FULL_DESTROY` when the flag is omitted) asks for those two calls anyway. The Vulkan validation gate passes it on the camera leg so object-leak reports still fire. The quit-gap run does not. On lavapipe those two calls take one shared teardown lock: the submit-thread join, the raster thread pool, or the shader-cache queue. The wait is tens of milliseconds up to about 150 ms and lands on whichever call takes the lock. When the instance destroy holds the Wayland display lock, the seat thread cannot mark, so the ping gap becomes that wait. A drop that returns to the caller still destroys both. The player quit unmaps the window and terminates, and the kernel reclaims the device. `lifecycle_driver_release=process_exit` records that. The lighting step is the first free. It waits any live flight fence and then the device before it frees the gbuffer, the work buffers, or the world fence. `wait_lighting_world` does not do that wait: once shutdown has started it returns so the poll loop is not blocked inside the free. A frame still queued after the 48 ms give-up is finished by this idle, not left for the free to race. Each driver call runs while a side thread dispatches the seat. A real driver round-trips the Wayland socket inside `vkDestroySwapchainKHR` and `vkDestroyDevice`. If the client is not reading, that round-trip waits out the driver timeout and the compositor reports the window as not responding. The window is unmapped after the surface is gone. `genos_window::exit` flushes stdout, prints `lifecycle_visible_quit_ms` from that unmap to the flush, and then terminates. Unix calls `_exit`, which does not run `atexit` or shared-library fini. On Windows the CRT `_exit` is `ExitProcess`, and that runs `DLL_PROCESS_DETACH` with the device still alive, so the loader would destroy it after the line. Windows calls `TerminateProcess` instead. Detach does not run, and the kernel reclaims the process. A shipping quit uses that call so the player does not wait for the driver's detach. Destroying the device on Windows would put that wait back on the path the player sees. Time inside the terminating call is not in the number, because the process is leaving. No driver detach runs after the flush on either platform. It is the only way out of the process.

`Renderer::open` returns a `ShutdownPermit`. `Lifecycle::new` is the constructor that consumes it. Dropping a live permit panics. Dropping the device without that release also panics, and that path does not call `vkDeviceWaitIdle`. In-frame device waits still pump the seat. A panic that is already unwinding leaks the device instead of waiting idle. The seat stays installed through destruction and is cleared when the window is unmapped.

The longest gap between those pumps is printed as `lifecycle_quit_gap_ms=`. Each phase prints `lifecycle_phase_begin=<name>` before the call and `lifecycle_phase=<name> ms=<milliseconds>` when it returns, so a hang names the phase that has not finished. `lifecycle_quit_total_ms=` is the wall time from the quit request to the exit call. `lifecycle_visible_quit_ms=` and `lifecycle_phase=exit_tail` are the stretch from the window unmap to that call, which is the quit the player sees. `lifecycle_drain_forced=1` means a fence was still unsignaled after 48 ms and destruction continued. The budget is 100 ms for the ping gap, for the visible quit, for each phase, and for the total. `--lifecycle-block-ms N` plants one wait of N milliseconds inside the device's fence poll (`drain_gpu`), with no pump inside the wait, so the quit-gap test can prove it catches a stall. Lavapipe signals a real fence at once. The plant is what fails the budget there. `GENOS_LIFECYCLE_BLOCK_MS` is the mirror and applies only when the flag was omitted. It is a test hook, not a player setting. A script thread that is still running is detached instead of joined.

A close that arrives before the device opens drops the window and returns. A close that arrives during the device open, or `--lifecycle-close-early`, quits through this lifecycle before the frame loop. `GENOS_LIFECYCLE_CLOSE_EARLY` is the mirror and applies only when the flag was omitted. It is a test hook, not a player setting.

Failure modes: a gap at or above 100 ms means teardown blocked the event thread (a device wait, a thread join, or a destroy step). A phase line at or above 100 ms names that step. A visible quit at or above 100 ms means the process was still alive after the window unmapped. `lifecycle_driver_release=process_exit` missing, or a `destroy_device` or `destroy_instance` phase, means quit waited on the driver lock. Exit 134 and `corrupted size vs. prev_size` mean the device was left for the driver's exit handler while other threads were still alive. A panic containing `dropped outside the app lifecycle` means the permit or the device was dropped without `Lifecycle`. The probes are the phase lines, `lifecycle_quit_gap_ms`, `lifecycle_visible_quit_ms`, `lifecycle_quit_total_ms`, `lifecycle_driver_release=process_exit`, the process exit code, `crates/window/tests/lifecycle_quit.rs`, and the permit tests in `crates/window/src/lifecycle.rs`. The quit-gap test covers the proof windows, the named windows (camera without `--proof`, stress and lighting with their panels), `genos-lighting --check`, the stress `lighting-ref` capture, and a quit while the script thread and the MCP listener are still running. It requires every phase, the visible quit, and the total under 100 ms. It plants a 2000 ms fence on camera, stress, and lighting, and that plant must show `drain_gpu` at or above 1000 ms while the visible quit stays under 100 ms. It also passes `--lifecycle-close-early` on those three binaries and requires a quit through this lifecycle before any frame line.

## Networking

- Replicated state: none. The window, the seat, and the shutdown phase stay in the process that opened the surface.
- Authority: that process. The compositor is the display server, not a game server.
- Prediction / rollback: none. Pointer lock and mode are requests. The compositor confirms them on a later pump.
- Determinism: the drain poll waits fences for at most 48 ms. The first destroy step then waits the device idle before it frees, so a queued frame is finished before its buffers go away. The quit gap is the longest dispatch interval. The visible quit is the unmap-to-flush interval, and the terminating call after that flush does not run driver detach. The phase lines are the per-step times. The player quit does not call `vkDestroyDevice` or `vkDestroyInstance` unless `--lifecycle-full-destroy` is set.
- Headless server: a gameplay server opens no window and does not run this lifecycle. `--headless` and `--proof` still map a window on a local compositor.

## Game use

Open with `Window::open`. Subscribe with `Window::on` before the loop, or later. A late subscriber receives the current size, and receives focus, lock, or fullscreen when those are active.

The events are:

- `Resized { width, height }`
- `Focused` and `Unfocused`
- `CursorLocked` and `CursorUnlocked`
- `ModeChanged(WindowMode)`

`Frame` reports `pointer_x` and `pointer_y` in window pixels. The origin is the top-left.

`Frame.wheel_y` is the vertical wheel for this pump, in notches. Positive is wheel up. The horizontal axis is ignored. On Wayland one wheel event arrives as up to three values in one pointer frame, and the window takes one: value120 (120 a notch) when it arrived, else the discrete notch count, else the continuous axis divided by 15 (a touchpad sends that one alone). Until 23 Nov 2026 the continuous value was taken as it came, so a notch of a click wheel read as 15. The Wayland window reports the right and the middle button (`BTN_RIGHT`, `BTN_MIDDLE`); until the same day it reported the left one only. `pump` clears the wheel after it copies the value out. `FocusGate` passes the wheel only while the window has focus.

Call `lock_cursor` when look capture starts. Call `unlock_cursor` when the pause menu opens. Call `set_mode` to ask for fullscreen.

Give `window.display` and `window.surface` to the renderer. The window does not draw.

`Window::set_size` requests the windowed client size in pixels. Use the width and height
returned by `pump`, since a tiling compositor can constrain the window. Fullscreen
uses the desktop size. The standalone game waits for the windowed mode event
before restoring the requested size.

Installed games open one 1280×720 window before reading scene assets.
The Vulkan renderer displays the title and a loading indicator before
compiling lighting pipelines. The spinner starts moving when the renderer
is ready. During scene construction a worker loads the world and sets the
opening camera. The window thread pumps events and refreshes the overlay
at up to 30 Hz. A close request exits without waiting for the loader.
The game then applies its saved display settings to the same window.
Project setup and the first world draw can still pause the animation.

For a launch check, run the installed executable with `--frames 5 --out <dir>`.
Confirm that the spinner moves during a long scene load and that `game.png`
shows the game. Loading frames do not count toward `--frames`. In `game.log`,
`renderer_ms`, `scene_ms` and `play_ms` measure elapsed time since the window
open request. `loading_frames` counts overlay refreshes. On a second launch,
resize the window during loading and close it before the scene finishes.

Standalone projects can supply `Preview::window_size`, `fullscreen`, `vsync` and
`fps_limit`. The default client size is 1280×720. VSync on requests FIFO. Off
prefers immediate, then mailbox, then FIFO. The default prefers mailbox,
then immediate, then FIFO. A positive frame limit counts work and presentation
time toward each frame budget. The game logs the requested settings and the
actual Vulkan mode when they change. Editor Play leaves the host window alone.

On a floating desktop with Vulkan, run
`cargo test -p genos-editor --lib resize_and_change_presentation -- --ignored --nocapture`.
This presents frames while changing client sizes, fullscreen and VSync and checks
the resulting drawable sizes. With a headless Weston compositor, use the Pixman
renderer and the Lavapipe Vulkan driver for this check.

## Limits

X11 opens when the session has `DISPLAY` and no `WAYLAND_DISPLAY`, and when a `WAYLAND_DISPLAY` connect fails. A named Wayland display does not fall back. X11 fullscreen is a `_NET_WM_STATE_FULLSCREEN` request, confirmed on a later pump. `WM_STATE` iconic, or an unmap, sets `Frame.minimized`. There is no compositor ping. `genos_window_dispatch` drains the X queue. `XI_TouchBegin`, `XI_TouchUpdate`, and `XI_TouchEnd` are the touch samples. The horizontal wheel is ignored. Win32 fullscreen is a borderless window the size of the nearest monitor, applied in `set_mode`, and reported on the next pump. Cocoa fullscreen is `toggleFullScreen`. The flag is set when the request is made, and `windowDidEnterFullScreen` confirms it. A side thread does not pump the Win32 queue or the Cocoa queue: messages stay on the thread that created the window. There is no compositor ping on Win32 or Cocoa. `WM_KILLFOCUS` releases the pointer grab. `SIZE_MINIMIZED` pauses the frame. A button press calls `SetCapture` and the matching release calls `ReleaseCapture`. Raw mouse motion asks for the packet size, reuses one buffer, and turns `MOUSE_MOVE_ABSOLUTE` into a pixel delta. The first absolute sample is not a delta. Cocoa pointer capture hides the cursor and stops it from moving. A precise scroll wheel is divided by 10 so a notch stays near 1. `windowShouldClose` returns no and sets the close request. `finishLaunching` runs before the window is ordered front, and each pump drains `nextEvent` then updates the windows. Modifier flags are the per-side device masks.

A listener cannot pump the window. Fullscreen is a request. The compositor can refuse it.

The frame thread does not spend more than 100 ms between seat dispatches while the window is mapped. A load, a device wait, and a quit that block longer than that miss a ping. The side thread that answers pings must not run at the same time as a present or `Window::pump`.

## Decisions

- [ADR 0004](../adr/0004-window-owns-focus-and-the-frame-pulls-state.md) gives the Wayland seat to this window.
- [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) forbids `winit`, SDL, and GLFW.
