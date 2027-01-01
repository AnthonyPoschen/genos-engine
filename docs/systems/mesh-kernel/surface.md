# surface commands

Part of [mesh kernel](../mesh-kernel.md). Registry rows for this family.

| Command | Kind | Doc |
| --- | --- | --- |
| `check` | read | Run topology, UV, skin, pose and budget checks. |
| `evaluate` | read | Score rig fit, deformation, clothing and skin integrity. |
| `project_uvs` | edit | Assign UVs by planar or box projection. |
| `mark_seams` | edit | Mark or clear UV seams on edges or a preset. |
| `seams` | read | List the edges still marked as seams. |
| `islands` | read | Group faces into UV islands cut by seams. |
| `unwrap_uvs` | edit | Unwrap islands; within is false, true, or stretch and density limits. |
| `pack_uvs` | edit | Pack UV islands into the unit square. |

## Notes

`islands` with `summary: true` gives `{faces, first}` per island. `evaluate` scores rig fit (bones inside the mesh), deformation, optional clothing poke-through (`inner` and `outer` part names), optional face/head part (`face`), optional bare-body skin integrity (`body` root skin part name and optional `separate` child parts such as eyeballs or hair: requires one continuous skin island, zero degenerate faces, zero folds over 100°, and sliver share at most 2%, and reports reference/region/seam counts), and the existing checks, and changes nothing. `check` runs all of `genos-meshcheck` (topology, UV, skin, pose, budget; optional `triangle_budget` and `texture_size`) and replies with its report and its failures, and changes nothing.
