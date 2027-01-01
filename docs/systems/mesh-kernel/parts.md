# parts commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `add_part` | create | Add a named part from vertices, faces, or the selection. |
| `part_add_verts` | edit | Add vertices to a named part. |
| `seam_add` | edit | Record a seam between two parts. |
| `seam_remove` | edit | Remove a recorded part seam. |
| `seam_check` | read | Check recorded part seams. |
| `seam_select` | select | Select the vertices of a recorded part seam. |
| `rename_part` | edit | Rename a part. |
| `set_part_parent` | edit | Set a part's parent. |
| `set_part_relation` | edit | Set a part relation: unique, mirror, or instance. |
| `set_part_color` | edit | Set a part colour, or null to take the parent. |
| `set_part_material` | edit | Set a part material recipe, or null to take the parent. |
| `remove_part` | edit | Remove a named part. |
| `parts` | read | List part names. |
| `part` | read | Summarise one part. |
| `inflate_part` | edit | Inflate a named part along its normals. |

## Notes

Parts: `add_part`, `rename_part`, `set_part_parent`, `set_part_relation`, `set_part_color` (`color` is linear `[r, g, b]`, each 0 to 1, or `null` to take the parent's), `set_part_material` (`material` is a recipe name, a reference to a `.recipe` file, or `null` to take the parent's; see [material recipes](../material-recipes.md)), `remove_part`, `parts`, `part` (a compact summary with the part's `color` and `material`; `vertices: true` drills down to ids), and `inflate_part`. A part's colour is saved with the document. With `part`, the image is that part's own map set (`part_textures`, saved in both formats): the part's faces and its child parts' faces draw it through their UVs, with the normal and ORM maps beside it, in place of the document's texture; a child part's own entry wins; the reply adds `faces`. A placed document draws each face in the colour of the deepest part holding all its corners, or of that part's nearest coloured ancestor; a face of no coloured part draws in the viewer's grey. A part is a named vertex set the agent nests as it likes (body, then arm, then forearm). Each one records a relation: unique, a mirror of another part across a plane, or an instance of a shared piece. `inflate_part` offsets a part along its normals and applies the same operation to linked mirrors and instances until the link is broken. It is an inflate, not a shell: `select_solidify` gives a sheet a back and a rim. Topology edits that clone a vertex (extrude, inset, loop cut, bevel) keep the new vertex in the same parts; weld remaps them; missing ids are listed as `missing` on the summary. Vertices a loop cut adds join every part and object that holds both ends of the edge they split.
