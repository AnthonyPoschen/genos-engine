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
- Give every part a material with `set_part_material`: `anodized_aluminium`, `parkerized_steel`, `painted_steel` (suppressors, light bodies), `polymer_black`, `polymer_tan` (coloured furniture, set by `tint`), `polymer_grip` (stippled grips), `rubber`, `brass` or `glass_lens`. A child part takes its parent's material. The names are the recipes in `assets/materials/` (see the `pbr-materials` skill). Give each top part a colour too.

## Attachments and slots

- The weapon body is one document. Each attachment is its own document, so each has its own budget and a game loads only the active ones.
- Put a socket on the body for each slot, on a bone (`add_bone weapon`, then `set_socket`). Give the socket the slot's name. Author each attachment with its origin at that socket: a rail clamp's lower face at y = 0, a muzzle device's rear face at z = 0.
- An attachment that must sit elsewhere on the same rail (the rear sight behind the optic socket) moves its own geometry, not the socket.
- `set_slot` with `mesh` options (a path and the key). A slot that can be empty is `optional`. The `default` options reproduce the reference look.
- See a configuration by `import_document` with `socket` for each active option into a scratch copy, then render it. The mesh viewer does not yet draw `mesh` options.
- Render every option in a slot against the default set, from the right, the left and three-quarter views, and read each picture.

## Keys and checks

- A `save` mints a key when the document has none. A document rebuilt from its batches gets a new key, which breaks the slot references. Put the old key back in the file before you save it into `assets/`.
- Delete scratch copies of an asset in `genos-debug/` before `genos-assets check`. The check lists `genos-debug/` documents and reports each copy as `key_duplicate`.
- Run `describe` on each document (no failures, no boundary loops), the `backfacing` count of each render, and `genos-assets check` (0 findings).

## Working without the editor

- `cargo run -p genos-meshkernel --example mesh_do -- DOC.json COMMANDS` runs one command or a list on a saved document and saves it back. Use it when the MCP server is not running.
- Keep each list one intent (one part, one subassembly). Save the lists you sent: they are the replayable record of the session, and a rebuild with a changed bevel is one replay.
- `mesh_do` has no undo (`undo` is not a document command). Copy the document before each list, and go back by copying the file back. Run each list once: a list run twice (for example after a reply was cut off) applies twice. Name the copies with an extension other than `.json` (`.snap`), or `genos-assets check` reports every copy as `key_duplicate`.
