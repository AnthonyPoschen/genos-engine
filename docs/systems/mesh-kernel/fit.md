# fit commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `sockets` | read | List resolved sockets, optionally posed by a clip. |
| `fit_to_layer` | edit | Fit named parts to a worn layer. |
| `contact_check` | read | Measure contact between parts and a layer. |

## Notes

A socket can be a surface socket (`set_socket` with `surface`), a slot can have `none` effects, `sockets` lists the sockets with what is worn, `fit_to_layer` records a fit shape and `contact_check` measures gear on the layer under it ([character fit](../character-fit.md)).
