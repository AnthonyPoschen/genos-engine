# links commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `links` | read | Read the document's asset links. |
| `set_skeleton` | edit | Set the skeleton asset link. |
| `set_anim` | edit | Set the animation asset link. |
| `set_clip_sets` | edit | Set the clip-set asset links. |
| `set_action` | edit | Add or replace a named action. |
| `remove_action` | edit | Remove a named action. |
| `set_socket` | edit | Add or replace a named socket. |
| `remove_socket` | edit | Remove a named socket. |

## Notes

References: `links`, `set_skeleton`, `set_clip_sets`, `set_action` and `remove_action` edit the document's key, skeleton, clip sets and own actions ([asset references](../asset-references.md)); `save` writes the document's key, the key the file at that path holds, or a new one, without an undo step, and `load` follows a moved reference by its key.
