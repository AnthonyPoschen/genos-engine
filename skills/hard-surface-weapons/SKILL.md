---
name: hard-surface-weapons
description: Use when you model a firearm, a weapon attachment, or other machined hard-surface prop with the mesh kernel. Covers licence-safe weapon references, scale from the rail pitch, side-profile prisms and lathes, rails and vent holes, attachment slots with sockets, part materials, and the checks. Load it after mesh-editing and mesh-references.
---

# Hard-surface weapons

The M4A1 (`assets/meshes/m4_rifle.json`, attachments in `assets/meshes/m4/`) and the M17-class pistol (`assets/meshes/pistol.json`) are the worked examples, built by the scripts in `assets/source/m4/build/`. The M4 references and dimension sheet are in `assets/source/m4/`, the pistol's in `assets/source/pistol/`. Read the `DIMENSIONS.md` before you start a weapon.

The engine's test rifle (`assets/test/meshes/test_rifle.json`, one attachment per slot in `assets/test/meshes/test_rifle/`) and test pistol (`assets/test/meshes/test_pistol.json`) show the document format: the frame, the `weapon` bone, the sockets, and the slots with `mesh` options. They are test fixtures for the held-weapon tests, not game art. `crates/meshkernel/examples/test_fixtures.rs` builds them.

## References

- Use U.S. government works. They are public domain: Army field manuals and training circulars marked "Approved for public release; distribution is unlimited" (FM 3-22.9, TC 3-22.9), PEO Soldier and SOCOM photographs, and DVIDS photographs. Do not use a technical manual copy that has a distribution restriction or a destruction notice.
- Search Wikimedia Commons through its API (`generator=search`, `prop=imageinfo`, `iiprop=extmetadata`). The reply gives the licence and the author of each file, so you do not open each page.
- A manufacturer's size (length, diameter) is a fact. Record it with the page you read. Do not copy a manufacturer's drawing or photograph.
- One side photograph of one rifle is the primary set. A product photograph on a white background is best, because a threshold cuts it out. Other photographs give the form of the attachments only.
- Record each file in `assets/source/<weapon>/CREDITS.md`: the page URL, the licence, the author, and how you changed the file (crop, resize).

## Scale and frame

- Measure the scale on the rail. MIL-STD-1913 slots are 10.0 mm apart. Take the period of the tooth row along one pixel row (an FFT of the dark/light row works). On the M4 photograph it is 12.56 px per slot.
- Check the scale against two known values before you trust it. On the M4: the front sight is 66 mm (2.6 in) over the bore, and the overall length falls on one of the four stock positions.
- Choose the frame once: +z forward, +y up, the bore on a fixed line. Write it at the top of the dimension sheet. Convert photograph pixels to metres with one small helper, not by hand.
- Match a render to the photograph: `render_view` with `yaw: -90` (the right side), `center` and `extent` from the photograph's frame, `size` equal to its width. Blend the render over the photograph and compute the silhouette IoU. The M4 default reached 0.78 with the stock in another position than the photograph.

## Build

- A part with a flat side profile (receiver, grip, stock, sight base, magazine, trigger guard) is a `prism`. Trace its outline on the photograph, convert it to `[z, y]`, and add it with `rotate: [0, -90, 0]` and the width as `depth`.
- A round part (barrel, muzzle device, suppressor, scope tube, castle nut, buffer tube) is a `lathe`. Walk the profile up the outside and down the bore. Add it with `rotate: [90, 0, 0]` and `at` on the bore. Use `closed: true` for a ring. A profile that walks down the outside is inside out.
- Round the cap edges of a prism with `bevel` (metal 0.8 to 1.5 mm, moulded polymer 4 to 8 mm). Keep the bevel under the shortest outline edge and the narrowest neck. A larger bevel folds the cap: the angled grip's 4 mm corner and 5 mm bevel gave 489 backfacing pixels.
- Build a rail as a core box and one tooth (4.77 mm long, 21.2 mm wide), then `select_array` with `count` copies at 0.01 m. The copies join the tooth's part.
- Cut holes and slots in two steps. Loop cut the band first, so each hole is whole faces. Select the faces by `normal`, intersect with the part, and subtract the bars with boxes (`box` in face mode tests face centres). Then `select_inset` with `region: true` and `select_shrink_fatten` with a negative distance. Do not use `select_extrude` with a negative distance: it turns the pocket walls inside out.
- Look at the clay with `render_view` `hard_edges: 40`. Plain smooth normals blur every 90 degree corner. The engine draws placed documents with flat normals, so the split copy is closer to the game picture.
- Model each control so it works: put it where the reference photograph shows it, and give it the form of its function. The first M4 trigger curved backwards (its finger face was convex), and the magazine release sat 50 mm forward of the button on the photograph. A trigger blade hangs from the receiver and curves forward to its tip; its finger face (the front edge) is concave, so a finger pushes it rearward. The magazine release button sits in the fence's pocket at the rear of the magwell, over the front of the trigger guard; the bolt catch is on the left at the same place. Gate a trigger on its side profile: the front edge's middle is behind the line from its top to its tip, and the push on the deepest point is within 20 degrees of rearward (`assets/source/m4/build/fit_check.py` `trigger`).
- Give every part a material with `set_part_material`: `anodized_aluminium`, `parkerized_steel`, `painted_steel` (suppressors, light bodies), `polymer_black`, `polymer_tan` (coloured furniture, set by `tint`), `polymer_grip` (stippled grips), `rubber`, `brass` or `glass_lens`. A child part takes its parent's material. The names are the recipes in `assets/materials/` (see the `pbr-materials` skill). Give each top part a colour too.

## Attachments and slots

- The weapon body is one document. Each attachment is its own document, so each has its own budget and a game loads only the active ones.
- Put a socket on the body for each slot, on a bone (`add_bone weapon`, then `set_socket`). Give the socket the slot's name. Author each attachment with its origin at that socket: a rail clamp's lower face at y = 0, a muzzle device's rear face at z = 0.
- An attachment that must sit elsewhere on the same rail (the rear sight behind the optic socket) moves its own geometry, not the socket.
- `set_slot` with `mesh` options (a path and the key). A slot that can be empty is `optional`. The `default` options reproduce the reference look.
- See a configuration in the mesh viewer: open the body document (`open_file`). The viewer draws the active option of each slot at its socket, with the maps baked beside the attachment document (`<stem>_albedo.png`, `_normal.png`, `_orm.png`). An attachment's own `mesh` slots are drawn too, down 4 levels. Switch an option in the Slots drawer, or with `editor_viewer` `viewer_view` `wear` ({slot: option}); the document does not change. An option that cannot be drawn (no file, no socket of the slot's name) shows its reason under it in the drawer and in `slots[].notes`.
- One attachment document can serve more than one slot. Author rail items +x out from the rail face, and give each rail's socket a `rotation`: the top rail turns the frame 90 degrees about z (+x up), the right rail 180 degrees. The viewer and the game place an option by its socket's position and rotation; `import_document` uses the position only.
- Seat every option on its socket, and gate it (`fit_check.py` `seat`): the mounting face (clamp, jaws, bushing) touches its mount at both ends. A clamp's jaws reach under the teeth tops and close on the dovetail. A suppressor needs a rear bushing on the barrel, or it floats round it. Every magazine has its top inside the magwell at one depth (the seat), its catch notch round the mag catch's axis (the release button's centre), and no gap between the magwell's mouth and the magazine in side view. The first PMAG was stretched from its top, so it hung 14 mm under the mouth.
- Check every pair of options in different slots for contact (1 mm) and every rail item against every optic's line of sight (`fit_check.py` `collide`). On the M4's top rail a 30 mm laser box blocked the red dot's axis; a 26.5 mm box clears it.
- Render every option in a slot against the default set, from the right, the left and three-quarter views, and read each picture.

## Keys and checks

- A `save` mints a key when the document has none. A document rebuilt from its batches gets a new key, which breaks the slot references. Put the old key back in the file before you save it into `assets/`.
- Delete scratch copies of an asset in `genos-debug/` before `genos-assets check`. The check lists `genos-debug/` documents and reports each copy as `key_duplicate`.
- Run `describe` on each document (no failures, no boundary loops), the `backfacing` count of each render, and `genos-assets check` (0 findings).

## Master and game mesh from one description

The M4, its twelve attachments and the pistol are built this way (`assets/source/m4/build/`, README there). Use it for a new weapon.

- Write one description that emits both levels: `hi` (bevels with 3 to 5 segments, 96 to 128 lathe segments, teeth, vents, knurling, screws, markings) and `lo` (the same outlines and the master's bevels wherever they are 0.8 mm or more, in 2 or 3 steps; half the master's lathe segments; real openings such as vents, slots and flutes; no knurling, screws or markings). Spend the budget: the first M4 game mesh was 2 121 faces of 10k and read boxy (hard 90 degree corners, faceted tubes); the second is 6.4k with round silhouette edges, so the baked edge highlights sit on rounded geometry. The low sits inside the cage offset of the high everywhere.
- Make the master with `subdivide {levels: 3, crease_angle: 30}`: corners stay sharp, bevels and curves smooth. The M4 body went from 34k to 1.9M faces in 13 s; attachments land at 35k to 400k.
- A part name is unique. Add the first piece with `part`, later pieces without it, each followed by `part_add_verts {name}` (the new piece is selected). `add_primitive` with an existing part name is refused.
- `mesh_do` takes at most 1024 commands a call: split a long list.
- Openings without a boolean: build the frame round them from pieces. The handguard's diagonal faces are recessed 2.5 mm, and strips and bars over them leave seven real vents; the front sight towers are a rear strut and a front post round an open window; the stock's flutes are gaps between skin panels. A solid shape where the photograph shows daylight costs IoU.
- Keep hidden surface out of the game mesh: the low stock is one full-width block, not a core under skins. Hidden faces take texels.
- The bake takes the master surface nearest the game mesh along its normal, inward or outward. Detail that stands on a face that coincides with the game mesh does not reach the normal or material maps (only the AO rays see it): the face under it wins at distance 0. Proud stamped letters on the M4 baked to 0 texels of their material. Sink the master's face deeper than the detail on it stands (`wkit` prism `sink`: 0.4 mm under the engravings, 1 mm under the magazine ribs), and the detail becomes the nearest surface.
- Markings are recessed engravings (`wkit` `engrave`): a grid sheet on the game mesh's face over the text, cells half a glyph pixel wide, the nodes inside the glyphs pushed in 0.3 mm (a 0.2 mm groove measured 0.14 to 0.17 mm in the 4096 bake). Each stroke is a V groove; a vertical wall is parallel to the bake's rays and leaves nothing in the normal map. The glyph cells are a child part with `stamped_marking` (paint fill, dirt, no wear), so the fill reads in the albedo too. Gate it on the baked maps (`fit_check.py` `markings`: integrate the baked normal along each word; the groove is at least 0.15 mm deep where the albedo is dark). Use neutral, functional text (`SAFE`, `SEMI`, `AUTO`, `PROPERTY OF U.S. GOVT`, rail numbers), never a maker's name or logo. An M4A1 selector reads SAFE, SEMI, AUTO (no BURST): SAFE forward of the hub, SEMI over it, AUTO behind it. Seen from +x the weapon points left, so text there runs toward -z.
- Place pressed or moulded panel detail from a reference, as fractions of the panel's width at heights down its length, so it follows the curve. A USGI magazine has two side ribs at 0.33 and 0.61 of the width from the front at the top, 0.37 and 0.67 at the bottom; the first model ran them diagonally off the front edge. Gate it on the master (`mag_ref_check.py`).

## Game-mesh UVs and the bake

- `project_uvs {projection: box, size: 1}`, then `pack_uvs {equalize: true, gap: 0.0005, texture_size: 4096}`. The box projection cuts a seam between faces that take different sides; `equalize` gives every island one texel density and lays tall islands flat. The M4 body: 71% of the map covered, 0.18 mm a texel at 4096.
- Do not `unwrap_uvs` a prism: its caps fan into narrow triangles (a bowtie) and the markings and edges smear. Before the seam fix a box projection overlapped a closed shell's sides; a 4096 bake covered 6% of the map.
- `genos-mesh-build` keeps the cage's UVs only when every face has them; otherwise it unwraps its own.
- Run the bake from the repository root, or pass `--materials` as an absolute path: the recipe folder is found from the working directory.
- A `--param` override lasts for one bake only. Record it in the build script (the pistol's coyote slide is `--param painted_steel.tint=0.42,0.33,0.22`).
- Normals: the bake, the mesh viewer and the game draw all use `Mesh::corner_normals(HARD_EDGE_DEGREES)` (55 degrees): smooth across bevels and curves, split at harder edges. A bevelled game mesh therefore shades its bevels smooth and keeps hard corners hard, and the map is lit against the normals it was baked against.
- Each foregrip attachment carries its own `foregrip_l` socket (where the off hand holds it); the rifle keeps one for no foregrip.

## Silhouette score

- Render the scoring copy in the photograph's configuration (the stock at the photograph's position, its optic, muzzle and magazine), from the right at the photograph's scale.
- Report two numbers: openings kept (the trigger guard, the front sight window and the stock's sling slot are real holes in the photograph) and openings filled in both. A plain hole fill makes the trigger guard solid in the photograph only. The M4: 0.843 kept, 0.860 filled (0.858 was the old score).
- Rank the misses on a grid (red: photograph only, blue: model only) and fix the largest first; on the M4 they were the optic's top, the front sight window and the stock's underside.

## Review renders

`genos-editor --headless --viewer-gpu` on a private headless Weston with lavapipe, `viewer_view` with `target` on the part and a close `distance`, and the `channel` (albedo, normal, roughness) when a picture looks wrong. A checker albedo of 2-texel squares tells a sampling limit from a bake problem (16-texel squares survive a 4x downsample and prove nothing). The atlas was read nearest-texel until the renderer's filtering fix; square blocks on worn edges meant that, not the bake. `viewer_view` `yaw` and `pitch` are radians (1.5708 is the right side of a weapon, -1.5708 the left); a value in degrees gives an end-on or upside-down view. The camera's near plane is 0.05 m: a `distance` that puts it inside the part shows the far face from inside, mirrored. `wear` takes option names; empty an optional slot with `hide_slots`.

## Weapon rigs and mechanism data

A weapon that moves has a rig in its mesh document and a mechanism file beside it. The M4 (`assets/weapons/m4_rifle.weapon`) and the pistol (`assets/weapons/pistol.weapon`) are the worked examples. The record is `docs/systems/weapons.md`.

- Use the standard role names for the bones, not names for one weapon: `bolt_carrier`, `charging_handle`, `slide`, `barrel`, `trigger`, `hammer`, `magazine`, `mag_release`, `bolt_catch`, `selector`, `ejection_port_cover`. Leave out a role the weapon does not have.
- Make each moving part its own part in the generator. Model the parts at rest: bolt forward, cover closed, trigger forward, selector on the detent that the `rest` value names.
- Give a moving part room to move. A part that slides into the receiver needs a slot in the model, not a solid. The M4 carrier runs back into a slot behind a real ejection port: the right wall is pieces round the port and a 0.8 mm skin behind it. A slide that runs back must show what is under it: the pistol barrel runs from the hood to the crown.
- Write the `.weapon` file: per role the parts, `motion` (`slide` in metres or `turn` in degrees), `axis`, `pivot` (the pin centre for a turn), `travel`, `rest`, `follows` (a leader and a map: the carrier follows the handle on a pull; the pistol barrel tilts from 3 mm of slide), and `clear_of` (the parts it must never cross). Then `cycles`, `pulls`, `lock_value`, `detents`, `cycle`, `durations`, `ejection`, `sockets`, `actions`, `face`, `park`. Read the part bounds with a short script on the game mesh before you choose pivots.
- Run `assets/source/m4/build/rig.py WEAPON DOC` (`install.py` runs it after an install). It adds a bone per role under `weapon` (head on the pivot), binds the parts with `lock_part_bone`, and puts the sockets on their bones: the ejection port on `weapon`, each grab and button on its role bone, the magazine socket on `magazine` (a held magazine then follows it).
- Run `genos-weapons --weapon FILE --gates` and `--calibrate`. All six gates pass, and each calibration is `CAUGHT`. The intersection gate found the M4 charging handle 3 mm inside the end plate at rest and in the stock's top at 80 mm of pull; the fix was in the model (the handle 3.2 mm higher, a 5 mm dip in the stock's top front), not in the travel.
- Run `fit_check.py` again: the seat checks must still pass after the rig.
- Map the hands in the `.weapon` file: `hands.clips` gives each action kind (`rack`, `release`, `mag_tactical`, `mag_empty`) its human clip (an AR: `rack_handle`, `bolt_catch_press`; a pistol: `rack_slide`, `slide_release`; both `mag_change_tactical`, `mag_change_empty`), and `hands.grips` gives each grip purpose (`handle`, `release`, `magazine`) the socket the left hand holds. Put a grab socket on its role bone where the fingers close, and turn it so its +Y points out of the side the hand comes from (+Y up for a top handle; `[0, 0, -90]` for a handle on the left side): the clip's wrist offset and the hand's turn (each reach window's `hand`) are in that frame, so one clip fits both, and the IK turns the hand with the socket (the side-handle fixture: 90 degrees off without it, 0.0 with it). A lever the hand presses (a `turn` role) does not turn the hand: the turn uses the socket's rest frame. A new weapon of a known kind needs no new clip. Check it with `genos-weapons --hand reload --start empty --clips assets/anims/humanoid_combat.clips` (events, travel) and on the character with the gates in `crates/scene-program/src/held_weapon_gates.rs`.
- A hand action is replicated state: `Event::Hand(kind, then_rack)` puts the kind, the start tick and two flags into `WeaponState.hand` (the 23-byte `net::encode`), and `hands::advance` fires its events at the clip's markers on every client. A remote client sets the server's state each tick (`HeldWeapon::receive`) and draws the same arm and parts; do not keep hand-action state outside `WeaponState`.
- What a rack or a change throws: a rack that clears a loaded chamber throws a live round from the port (`HeldWeapon::round`, seeded by the rack's start tick); an empty change drops the old magazine at the clip's `drop` marker (it falls and lies on the ground for `DROP_SECONDS`), a tactical change keeps it in the hand to the pouch and back; a magazine out of the weapon and out of the hand sits in the pouch (the clip's `stow`, on the chest bone). The weapon's magazine attachment gets a second joint (the spare), the one the hand draws from the pouch while the old one falls.
- The muzzle flash is a lit marker for 30 ms: the renderer has no emissive or particle path for a skinned character yet (issue #568).
- Look at the mechanism: `genos-weapons --dump` gives the bone transforms per tick, and a copy of the document posed by those transforms, drawn with `render_view hard_edges: 40`, gives clay pictures at any tick. In the viewer, open the Weapon drawer, or send `viewer_view` `{weapon: {action: fire}, clip: weapon, time: T, play: false}` and step `time` to hold frames of the cycle.

## Working without the editor

- `cargo run -p genos-meshkernel --example mesh_do -- DOC.json COMMANDS` runs one command or a list on a saved document and saves it back. Use it when the MCP server is not running.
- Keep each list one intent (one part, one subassembly). Save the lists you sent: they are the replayable record of the session, and a rebuild with a changed bevel is one replay.
- `mesh_do` has no undo (`undo` is not a document command). Copy the document before each list, and go back by copying the file back. Run each list once: a list run twice (for example after a reply was cut off) applies twice. Name the copies with an extension other than `.json` (`.snap`), or `genos-assets check` reports every copy as `key_duplicate`.
