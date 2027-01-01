# rig commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `add_bone` | create | Add a bone at rest. |
| `set_bone_parent` | edit | Give a bone a new parent. |
| `move_bone` | edit | Move a bone's rest position or tail. |
| `rename_bone` | edit | Rename a bone and keep its weights. |
| `set_weights` | edit | Set explicit skin weights. |
| `transfer_weights` | edit | Transfer weights from one part to another. |
| `auto_weights` | edit | Compute automatic skin weights. |
| `smooth_weights` | edit | Smooth skin weights. |
| `lock_part_bone` | edit | Lock a part to one bone. |
| `add_twist_bones` | create | Add humanoid twist bones. |
| `add_corrective_shape` | edit | Add a corrective shape. |
| `record_slot_shape` | edit | Record a slot shape from a sculpt. |
| `correctives` | read | List corrective shapes and their drivers. |

## Notes

`set_weights` without `vertices` weights the selection.
