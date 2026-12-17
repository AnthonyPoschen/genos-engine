# Genos Engine

Genos Engine is the game runtime and the Linux editor in this repository. The hosting product stays in the `genos` repository.

## Language

**Runtime**:
The program that runs a game on a device.
_Avoid_: Engine, player, host

**Editor**:
The Linux program an author uses to make a game.
_Avoid_: Editor pod, IDE

**Author**:
The person who makes a game in the editor.
_Avoid_: User, developer, customer

**Player**:
The person who plays a game in the runtime.
_Avoid_: User, client

**Game**:
A product the runtime runs.
_Avoid_: Title, server, slot

**Platform**:
Linux, Windows, or macOS as a place the runtime runs.
_Avoid_: Target, backend

**Display server**:
X11 or Wayland on Linux.
_Avoid_: Backend

**Window**:
The operating-system object that shows a surface and can take focus.
_Avoid_: Viewport, canvas

**App lifecycle**:
The owner of shutdown. The event loop stops producers, drains the GPU by polling fences, destroys the device, unmaps the window, and then exits. Opening the device returns a permit that this owner consumes. Dropping the device without that owner panics and does not wait idle.
_Avoid_: quit path, teardown helper

**Surface**:
The renderable area a window presents.
_Avoid_: Swapchain, framebuffer, screen

**Focus**:
The state in which a window receives the keyboard and the pointer from the display server.
_Avoid_: Active, selected

**Input system**:
The owner of the keyboard, the mouse, the gamepad slots, and the touch points.
_Avoid_: Input manager, event bus

**Device**:
The keyboard, the mouse, one gamepad slot, or the touch surface.
_Avoid_: Controller, peripheral

**Gamepad slot**:
A stable player slot for one gamepad. Slot 0 stays player one while that gamepad is disconnected.
_Avoid_: Joystick index, controller id

**Glyph set**:
The picture family for the device the player is using: keyboard and mouse, Xbox, PlayStation, Steam Deck, a generic gamepad, or touch. The input system reports the active family.
_Avoid_: Icon theme, prompt set

**Touch point**:
One finger sample: an id, a position, and a phase. The window writes the points. The input system does not read the touch hardware.
_Avoid_: Touch event, pointer event

**Gesture**:
A tap, a swipe, or a pinch recognized from touch points. An action binds one gesture.
_Avoid_: Touch event, flick

**Input code**:
The shared token for a key, a mouse button, or a gamepad control.
_Avoid_: Keycode, scancode, virtual key

**Bone group**:
A named set of a skeleton's bones, each with a weight 0 to 1, in its `.skeleton` document. A layer uses one as its mask.
_Avoid_: Bone set, mask asset

**Animator**:
A `.anim` document: named parameters, a base graph, and layers. It plays one character from those parameters.
_Avoid_: Anim blueprint, controller

**Layer**:
A graph played over the base pose through a bone group, in override or additive mode, at a weight from a parameter.
_Avoid_: Slot (a slot holds options), track

**Action**:
A named intent in a game, such as jump or move.
_Avoid_: Event, command, binding

**Action map**:
The set of bindings from input codes to actions for one player.
_Avoid_: Input map, control scheme

**Binding**:
The input codes that fire one action.
_Avoid_: Mapping, shortcut

**UI binding**

The named value or action a control in the editor can use. The editor reports which widgets fit, whether a value can be read or written and when it is available.

**UI layer**

A set of editor presentation choices. Engine defaults apply first, followed by the author's system file, the project file and any changes for this session. Each layer replaces only the fields it supplies.

**Ask**

The editor's local request queue. A listening agent checks for new requests. A claim reserves a request for one agent until completion, release, cancellation or loss of contact.

**Walkthrough**

A voice request recorded from the editor toolbar. A timeline ties selections, pinned panels, camera views and editor actions to the recording so an agent can follow a demonstration across objects and assets.

**Pinned panel**

A floating panel for one placed object. It stays at a screen position while the selection or camera changes. Each panel retains its own scene handle. Pinning a panel leaves the set of objects affected by a move unchanged.

**Camera**:
The view a game uses to look at the world.
_Avoid_: Viewport, spectator

**Scene handle**:
A stable name for one placed object. It is an index plus a generation. A stale generation misses after the slot is reused. The floor's handle is index 0, generation 1, and its MCP string stays `floor`. A handle may name a parent. The world translation is that parent's world transform times the local position.
_Avoid_: Entity id

**Gizmo**:
A virtual object the editor draws on a selection so the author can drag it. Translate, rotate, and scale are three modes of the pose gizmo. A component registers its own gizmo, such as a vision range. Dragging a handle writes that component. A gizmo is not placed in the game world.
_Avoid_: Widget, manipulator

**Virtual object**:
The primitives and handles of one gizmo. They exist for visualisation and for the drag. They are not solids, lights, or colliders.
_Avoid_: Entity, prop

**Prefab**:
A `.prefab` file of components. Spawning it copies those components onto new scene handles. An override is a component on the instance. The room script stays a script.
_Avoid_: Blueprint

**Agent endpoint**:
The loopback MCP session on the running camera. An agent reads and edits the live scene there.
_Avoid_: Editor, game network

**Ground plane**:
The horizontal XZ plane. Up is positive Y. Yaw 0 looks along -Z. Positive yaw turns toward +X.
_Avoid_: Floor

**Character controller**:
The input map that moves the camera on the ground plane and turns the view.
_Avoid_: Physics body, pawn

**Position**:
A point in the world. Y is up. The camera and each placed object store one.
_Avoid_: Coordinate, transform

**Direction**:
A vector that aims a view or a movement.
_Avoid_: Heading, bearing

**Body**:
A simulated mass. It has a position, an orientation, a linear velocity, an angular velocity, a motion quality, and a shape.
_Avoid_: Character controller, pawn

**Angular velocity**:
How fast a body turns, in world space, radians per second. The step integrates it into orientation. Rotational energy is `½ ωᵀ I ω`.
_Avoid_: Spin rate, torque

**Motion quality**:
How far one body's collision looks ahead in a single physics step. Discrete uses the current bounds. Speculative uses a margin. Swept is the time-of-impact path.
_Avoid_: CCD mode, collision flag

**Speculative contact**:
A contact generated inside `min(speed * dt, speculative margin)` so the solver can stop a body before it overlaps.
_Avoid_: Sweep, raycast

**Time of impact**:
The moment a swept pair's gap closes. The step advances that pair to the moment, solves the contact, and repeats.
_Avoid_: Sweep, raycast

**Conservative advancement**:
An upper bound on how fast a gap can close: `gap / (|v_a − v_b| + |ω_a| r_a + |ω_b| r_b)`. The step uses it with no scale factor.
_Avoid_: Closest-point velocity, time of impact scale

**Physics step**:
One update that moves bodies by gravity, contact, and springs. A speculative body can stop inside its margin. A swept pair advances to the time of impact. A broken bond swaps in chunk bodies from a fracture asset. A vehicle, when present, adds domain forces on one chassis body before that body is integrated. A wide orbit on that chassis replaces the linear pose after the step.
_Avoid_: Lighting ray, cascade

**Vehicle**:
Extra state on one chassis body. The chassis is that body's index. Ground, aircraft, and space are optional payloads. A wheel, a wing, and a thruster are not bodies. The aircraft payload applies steady lift, drag, and thrust at the centre of mass. Its lift coefficient is stored. Angle of attack is not read. The landing trial sets that payload and wheeled ground together. Space combined with either is outside the current trial.
_Avoid_: Body id, pawn

**Chassis payload**:
The ground, aircraft, or space block on a vehicle. Wheels exist only in the ground payload.
_Avoid_: Shared stick, component

**Wheel ray**:
A segment from a wheel's attach point along its chassis-frame direction, from the minimum length to the maximum length, excluding the chassis. G1 hits a plane or a box. A mesh is a miss. The suspension force is a spring-damper along that ray.
_Avoid_: Speculative contact, time of impact

**Tyre slip**:
The ground payload's in-plane force from a wheel's spin against its contact speed. Longitudinal slip is `(omega * radius - forward speed) / max(planar speed, slip denominator)`. Lateral slip is the angle from the direction of travel, `atan2(lateral speed, |forward speed|)`. The force uses a three-point curve and is capped by the suspension load. It is not a contact-solver row. A wheel with no positive radius applies none.
_Avoid_: Pacejka, wheel body

**Gearbox**:
The ground payload's torque path when a drive block is present. A table of rpm and torque is interpolated. `gear` picks a ratio, including a negative reverse, then a final drive. Engine speed is the mean spin of the driven wheels through that ratio. An open differential writes the same torque to each driven wheel. The clutch is 0 or 1. Wheel spin integrates from that torque and the tyre reaction. No drive block leaves wheel spin as the game wrote it.
_Avoid_: Limited-slip differential, clutch slip

**Thruster**:
A force on the space payload. Throttle times max force along the chassis-frame direction, and torque `r × F` about the chassis origin. The existing integrator consumes that torque. Gravity stays the world's gravity.
_Avoid_: Rocket body, orbit

**Wide position**:
The `f64` metres of an orbit's integration state, and of the world origin subtracted from it. The chassis pose is that position minus the origin, stored as `f32`. "Math positions stay `f32`" is superseded by ADR 0048 (accepted by Anthony 2026-12-11): world positions are `f64` **World positions**.
_Avoid_: f32 position, double vector

**Orbit**:
The wide position, wide velocity, and gravitational parameter on a space payload. The step integrates them with velocity Verlet. A live thruster's force over mass is part of that acceleration. A body with no orbit is not pulled.
_Avoid_: Thruster, gravity field

**Bond**:
One link in a breakable: two chunks, or a chunk and the world, plus the shared area and the health left.
_Avoid_: Joint, spring

**Breakable**:
One authored object that simulates as a single body until a bond breaks, then swaps in chunk bodies from its fracture asset.
_Avoid_: Mesh collider, destructible mesh

**Chunk**:
One piece of a fracture asset. It is not a body until a hot-swap spawns it.
_Avoid_: Fragment, shard

**Hot-swap**:
Replacing the intact stand-in for a broken branch with that branch's child bodies in the step that breaks the bond.
_Avoid_: Runtime fracture, rebake

**Debris**:
A spawned chunk under the debris volume. It sleeps quickly, it does not collide with other debris, and it can be removed when the debris budget is full.
_Avoid_: Particle, gib

**Fracture asset**:
The cooked `.gfract` file: the chunk hierarchy and the bond graph. The physics step reads it. The step does not cook it.
_Avoid_: Mesh, texture

**Codimation**:
A looping move of one solid through fixed positions.
_Avoid_: Animation clip, tween

**Omarchy**:
The Linux desktop the editor must fit first.
_Avoid_: Hyprland

**Native call**:
A call from the runtime or the editor straight to an operating-system API or to Vulkan.
_Avoid_: Middleware, toolkit, framework

**Breaking Point**:
The 2013 C++ engine in `AnthonyPoschen/Breaking-Point`. It is a reference for math and camera ideas.
_Avoid_: Genos Engine, the runtime

**Lighting**:
The light that reaches a surface from an emitter or from another surface. GI lighting terms are defined in [docs/lighting/GLOSSARY.md](docs/lighting/GLOSSARY.md), which is authoritative for lighting names. The radiance-field, radiance-cascade and world-probe entries below are GI v1 terms only.
_Avoid_: Shader, material

**Radiance field** (historical, GI v1):
The light traveling through the scene, split into distance ranges.
_Avoid_: Lightmap, g-buffer

**Radiance cascade** (historical, GI v1, removed 2026-10-12):
One distance range of the radiance field. A near cascade stores more positions, and a far cascade stores more directions.
_Avoid_: Cascade shadow map, lightmap

**World probe** (historical, GI v1; not the GI world radiance cache):
A coarse probe in the world, past the nearer cascades. It carries material-colored light those ranges miss.
_Avoid_: Light probe, reflection probe, lightmap

**Script**:
Rhai code that a game or a mod runs inside the runtime. A script calls engine functions, and it does not call the operating system or Vulkan.
_Avoid_: Python, Lua

**Mod**:
A set of scripts and data that changes a game without a change to the engine.
_Avoid_: Plugin, native library

**System record**:
The living note for one engine system. It states the goal, the intent, the code, the game use, and the limits. It changes when those facts change.
_Avoid_: ADR, spec

**UI element**:
A rectangle in a UI tree. It has a size rule and a look.
_Avoid_: Widget, control

**Screen root**:
A UI element placed on the viewport. It stays when the camera moves.
_Avoid_: HUD, canvas

**World root**:
A UI element placed on a world point. Its screen rectangle follows that point.
_Avoid_: Billboard, sprite

**Dock**:
The editor's split layout: viewport, selection panel, and a bottom leaf. A ratio is the share of a split.
_Avoid_: Widget, window manager

**Keyframe**:
A time and a value on one channel of an editor curve, plus the two tangent offsets around it.
_Avoid_: Sample, plot point

**Tangent handle**:
The grab that sets one tangent offset of a keyframe. Hermite mirrors the other offset. Bezier does not.
_Avoid_: Control point as a name for the key itself

**Playhead**:
The time the curve editor reads. It is a vertical line on the plot.
_Avoid_: Cursor, when that word means the pointer

**Port**:
A point on a node graph where a wire starts or ends. An output connects to one input. An input takes one wire.
_Avoid_: Pin, socket

**Clear target**:
The viewport leaf's stand-in image: a width, a height, and a flat colour. It is not a scene render.
_Avoid_: Framebuffer, when the renderer has not sampled one

**Asset**:
Data a game holds after a load. An image, a mesh, PCM samples, and a font are assets.
_Avoid_: Resource, content

**Asset key**:
A stable random id on an asset's line in the asset registry, and inside a document that holds its own. An edit does not change it. A reference uses it to find the asset after a move. It is not `AssetId`, which is the content hash.
_Avoid_: GUID, UUID, asset id

**Asset registry**:
`asset-registry.jsonl` at the project root: one line per asset with its key, path, content hash, size, and created and updated times. A line whose file is gone and unmatched is lost.
_Avoid_: Asset database, meta file

**Asset reference**:
A path plus an asset key, with the field that holds it. The path is primary. The key is the fallback when the path finds no file.
_Avoid_: Link, dependency

**Logical asset**:
One thing a person or an agent looks for (a weapon, an optic, a material), with its companion files folded under its main file. The catalogue, the search and the Assets panel list logical assets, not files.
_Avoid_: Asset group, bundle

**Companion file**:
A file that belongs to a main file and is not looked for on its own: a baked map (`<main>_albedo.png`), a material legend (`<main>_materials.json`), a `.weapon` rig, a manifest.
_Avoid_: Sidecar, child asset

**Family**:
A folder that holds what is unique to one thing: `assets/weapons/<name>/`, `assets/characters/<name>/`.
_Avoid_: Package, bundle

**Library**:
A folder of things that several families share or a player swaps: `assets/attachments/<category>/`, `assets/magazines/`, `assets/clothing/`, `assets/materials/`.
_Avoid_: Shared folder, common

**Manifest**:
A `.manifest` document at the root of a family or library item: its role, one-line description, tags, files, and the mounts it provides or its slots accept.
_Avoid_: Meta file, descriptor

**Mount standard**:
A named physical interface (`picatinny`, `thread_1_2x28`, `stanag_well`, `humanoid_body`) with parameters. A slot accepts one; an item provides one. Fit is a match of standards plus per-weapon overrides, not a list of parts.
_Avoid_: Compatibility list, adapter

**Skeleton**:
A `.skeleton` document: bones and a bind pose that meshes share. A mesh names one.
_Avoid_: Rig file, armature asset

**Skin clip**:
Keys on the bones of one skeleton, in a clip set or inside a mesh document. It is not the PCM clip.
_Avoid_: Animation clip, when the PCM clip could be meant

**Clip set**:
A `.clips` document: an array of skin clips for one skeleton, with optional actions that group them into variants. A mesh opts in to a clip set.
_Avoid_: Animation library, anim pack

**Action**:
A name for one or more skin clip variants, for example `death`. A game plays one variant or picks one with a seed.
_Avoid_: Animation, move

**Slot**:
A named place on a mesh with one or more options. One option is active. An optional slot can have none. A material slot in `genos-meshasset` is a different thing: a material binding.
_Avoid_: Socket, attachment point

**Region**:
A part of a wearer's mesh that a slot hide names, as a set of faces: the faces whose corners are all in the part or its children. The reference-work regions of a mesh document are a different thing.
_Avoid_: Face group, mask, zone

**Slot hide**:
The regions a slot option hides while it is equipped. Boots hide the feet. The hidden faces are not drawn and are not checked. A slot's `none` can hide and shape too, while the slot wears nothing.
_Avoid_: Cull, mask

**Slot shape**:
A corrective shape driven by equipped slot options, not by a bone angle. An option names the shape and a weight. Its offsets go on the rest positions before skinning, for example `ear_tuck` under a helmet.
_Avoid_: Morph target, blendshape (for this driver)

**Scope portal**:
The hole a magnified optic's lens makes in the weapon: the weapon's surfaces past the lens plane, inside the cone from the eye through the lens, are not drawn, so the zoomed world shows there. It is not a second camera.
_Avoid_: Picture-in-picture, render target, scope texture

**Exit pupil**:
The small disc behind a magnified optic, at its eye relief, through which all its light leaves. An eye off it or too far from it sees the scope shadow.
_Avoid_: Eye box (for the shader term)

**Socket**:
A named frame on a mesh document: a position and a rotation in the rest pose, on a bone or in the document's own frame. A character's `weapon` socket holds a weapon. A weapon's `grip_r` socket goes to it, and the weapon's `foregrip_l` socket is an IK target for the other hand.
_Avoid_: Slot, attachment point, port

**Surface socket**:
A socket anchored to the mesh surface: a vertex, or a face and one weight per corner, with an offset in the surface frame there. It follows the shaped and skinned surface, so a pouch socket on a vest moves when a fit shape tightens the vest.
_Avoid_: Vertex socket, attachment point

**Fit shape**:
A slot shape that `fit_to_layer` records: it moves gear onto the layer under it in one worn configuration (top `none`: `vest_fit_bare`). Rigid sub-parts move whole.
_Avoid_: Shrinkwrap, conform shape

**Plant curve**:
A clip curve per foot, `foot_l_plant` and `foot_r_plant`: 1 while the foot is on the ground, 0 in the air. Foot IK moves a foot onto the ground by that share.
_Avoid_: Contact track, foot lock

**Look-at**:
The animator's turn of the neck and the head toward a look direction after the layers, each bone a share of the turn and at most its limit.
_Avoid_: Head tracking, aim, when the aim offset is meant

**Stance**:
A second set of directional samples (a crouch, an aim stand) that the animator blends over the base set by a weight parameter, on the same movement angle, speed and phase.
_Avoid_: Pose set, posture layer

**Turn in place**:
A one-shot clip the animator plays over the whole body when the body's yaw error passes a threshold while the character is still. At its end the host turns the body by the clip's yaw.
_Avoid_: Pivot, spin

**Carry**:
The upper-body pose that holds the weapon with both hands while the character does not aim (the rifle at the low ready). It plays at `hold`, under the aim.
_Avoid_: Idle arms, rest pose

**Re-grip**:
A one-shot upper-body clip from the relaxed arms to the carry. The carry layer plays it each time `hold` comes back from 0, then hands over to the carry.
_Avoid_: Grab, pick-up

**Anchor**:
The bone whose turn an upper-body layer holds in the root's frame after its mask blend, so the bones under it follow the layer's clip whatever the base does to the pelvis and spine.
_Avoid_: Root-space bone, world lock

**Smooth fade**:
A layer, stance or IK weight that eases in and out (`"ease": "smooth"`): its speed is 0 at the start and the end of a blend and does not change in steps when the target changes.
_Avoid_: Ease curve, soft blend

**Held mesh**:
A slot option that shows another mesh document, placed by its `grip_r` socket on the character's `weapon` socket. It moves with that socket's bone.
_Avoid_: Attached part, prop

**Material recipe**:
A `.recipe` document (`genos-material-recipe`): a base colour, roughness and metallic, a detail pattern, and material parameters. The mesh build turns it into baked maps. It is not the line-based `.material` file.
_Avoid_: Shader, smart material, material graph

**Material parameter**:
A named value of a material recipe with a default and a range, for example `wear` or `tint`. A build can override it.
_Avoid_: Uniform, property

**Part material**:
The material a mesh part names: a material name that the build finds in the materials folder, or an asset reference to a material recipe. Child parts without one take their parent's.
_Avoid_: Material slot (that is the `genos-meshasset` binding)

**Detail pattern**:
The procedural fine surface of a material recipe, for example fabric weave or knurling, with a period in metres.
_Avoid_: Detail texture, noise

**Material ID map**:
A baked image with one flat colour per material. Each texel shows one material.
_Avoid_: ID mask, colour ID

**ORM map**:
One baked image: R ambient occlusion, G roughness, B metallic.
_Avoid_: Packed map, mask map

**Tint mask**:
A baked RGBA image. Each channel covers one tintable material, so a game can multiply that region by a tint colour without a new bake.
_Avoid_: Colour mask, dye mask

**Byte source**:
The supplier of bytes for one load. A file path and a memory block are byte sources.
_Avoid_: Stream, backend

**Texture map**:
One image with frame rectangles and named clips for 2D animation.
_Avoid_: Sprite sheet, atlas

**Object layer**:
The collision group on a body. Layer 0 is static, layer 1 is dynamic, and layer 2 is debris. The world pair table decides which groups produce a contact. Debris does not meet debris.
_Avoid_: Collision channel, mask bit

**Island**:
The set of dynamic bodies joined by a contact. They sleep together and they wake together.
_Avoid_: Sleep group, simulation island

**Loading**:
The system that turns byte sources into assets. Loading does not play audio and does not upload to a GPU.
_Avoid_: Asset manager, content pipeline

**Clip**:
Cooked or decoded PCM a sound source plays.
_Avoid_: Sample bank, cue

**Sound source**:
One playing clip. The mix type is `Source`.
_Avoid_: Channel

**Voice**:
The pool slot that keeps one sound source playing across quanta. A voice handle identifies one play. A later play in the same slot has its own handle.
_Avoid_: Channel, track

**Listener**:
The pose the mix hears from. The camera supplies the position, the facing, and the velocity.
_Avoid_: Ear, audio listener object

**Audio bucket**

A game-defined group of sounds that share a volume and mute control. Each play belongs to one bucket. The master volume applies to every bucket.

**Audio bus**:
A named sum of sound sources. World, music, and UI sum into the master output.
_Avoid_: Mixer group, channel group

**Transmission**:
The gain along the straight path through occluders, `exp(-absorption * thickness)`.
_Avoid_: Occlusion ray, obstruction

**Sound device**:
The operating-system playback endpoint. Linux writes ALSA, Windows writes WASAPI, and macOS writes CoreAudio. A console adds an endpoint that writes the same finished buffer.
_Avoid_: Audio backend, audio engine

**Resident clip**:
A clip decoded before it plays.
_Avoid_: In-memory bank

**Disk-fed clip**:
A clip whose samples are read from the cooked file ahead of the playhead.
_Avoid_: Stream, streaming buffer

**Reverb zone**:
A world box that sets the listener's reverb send. Transmission is what changes the straight-path gain.
_Avoid_: Reverb volume, audio volume

**Command tape**:
The timed mix commands an offline render plays. The cross-platform test hashes that render.
_Avoid_: Event list, sound script

**Navigation mesh**:
The walkable ground as convex polygons, baked from collision geometry for one agent profile.
_Avoid_: Waypoint graph, recast mesh

**Navigation tile**:
One square of a navigation mesh that can be rebuilt on its own.
_Avoid_: Chunk, sector

**Agent profile**:
The radius, height, step, and slope a navigation mesh was baked for.
_Avoid_: Character class, capsule

**Off-mesh link**:
A jump, a ladder, or a door crossing that is not a walk along polygons.
_Avoid_: Portal, teleporter

**Planner**:
The search that computes a path on a navigation mesh or on the sparse volume graph.
_Avoid_: Behavior tree, AI controller

**Corridor**:
The polygon sequence a planner returns, together with the taut path pulled through that sequence.
_Avoid_: Spline, steering path

**Navigation intent**:
The replicated goal and the next corner. A player runtime follows it and does not search.
_Avoid_: Path blob, flow field

**World position** (proposed, ADR 0048):
A position in `f64` metres from the map's south-west corner at sea level. The scene, physics bodies, the server, and scripts store it. The GPU never sees it.
_Avoid_: Double vector, absolute position

**Camera-relative position** (proposed, ADR 0048):
A world position minus the camera's world position, narrowed to `f32`. It is what the GPU receives.
_Avoid_: View position, local position

**World cell** (streaming; ADR 0049, 256 m accepted by Anthony 2026-12-11):
One square of the world grid, 256 m by default, that loads and unloads as a unit. It owns the objects whose pivot is in it. The lighting cache also has a "world cell" (a cache cell, 25 cm and up). Two systems share the word by decision. In lighting text, write "world cell (streaming)" or "world cell (lighting cache)".
_Avoid_: Stream cell, chunk, tile, sector

**Asset handle** (proposed, ADR 0049):
A counted reference to one resident asset. A clone adds one to the count. A drop removes one.
_Avoid_: Asset pointer, resource handle

**Residency cache** (proposed, ADR 0049):
The resident assets whose count is zero. They stay loaded until a budget needs their bytes.
_Avoid_: Garbage list, unload queue

**Far stand-in** (proposed, ADR 0049):
A merged, simplified mesh with a baked material that draws in place of a group of far world cells.
_Avoid_: HLOD actor, proxy

**Terrain layer** (proposed):
One PBR material that the terrain blends by weight. Rules and painted overrides give the weights.
_Avoid_: Splat, texture layer

**Biome** (proposed):
A named rule set for an area: terrain layers, foliage scatter, wind exposure, and an audio reverb preset.
_Avoid_: Zone, region

**Wind field** (proposed):
The world-anchored grid of wind velocity around the camera that moves foliage.
_Avoid_: Wind zone, wind volume

**Server** (proposed, core-networking plan):
The runtime process that is the only writer of replicated state. It can be headless.
_Avoid_: Authority runtime, host

**Client** (proposed, core-networking plan):
A runtime process that a player uses. It predicts its owned body and interpolates the rest.
_Avoid_: Player runtime, peer

**Interest** (proposed, core-networking plan):
The set of `NetId`s a connection may receive. It follows the world cells near the connection's view body.
_Avoid_: Relevancy (that is the asset set), scope
