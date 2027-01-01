# inspect commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `add_primitive` | create | Add a primitive mesh. |
| `add_template` | create | Add a named template mesh. |
| `describe` | read | Describe the open document. |
| `read` | read | Read the document as JSON. |
| `set_texture` | edit | Set the document or part texture. |
| `add_feature` | create | Add a named feature. |
| `flip_faces` | edit | Flip selected or named faces. |
| `subdivide` | edit | Subdivide the mesh or named parts. |
| `mesh_settings` | read | Read mesh settings. |
| `set_mesh_settings` | edit | Write mesh settings. |
| `command_schema` | read | List registered commands, or one command's schema. |

## Notes

`describe` reports counts, part count, and the topology failures. `read` returns every id and position. `add_primitive` takes `at`, or the older name `position`. `flip_faces` without `faces` uses the selected faces. `set_texture` (`path` to a PNG or JPEG, or `null`) gives the document a base-colour image; the file is decoded when it is set, so a bad path is refused then, and the reply has its size and `unmapped_faces`. `describe` lists `part_textures`. A placed document draws the image through its UVs when every face has UVs, and its part colours otherwise. The path is saved with the document and `describe` shows it.
