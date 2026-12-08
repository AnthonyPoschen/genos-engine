# Genos Engine agent skills

Skills for agents that drive the engine through its MCP tools. Each folder holds one skill: a `SKILL.md` with `name` and `description` frontmatter, plus any helper files it names.

The repository root is the plugin root, so the same folder installs in Claude Code (`.claude-plugin/`) and Cursor (`.cursor-plugin/`). The plugin version is the engine version in `editor/Cargo.toml`. Bump both together at each engine release.

| Skill | Use it when |
|---|---|
| `mesh-editing` | Any session that edits a mesh through `mesh.doc_*`. Load it first. |
| `humanoid` | Building, rigging, weighting or animating a humanoid character. Load it with the mesh skills; it routes to `MESH.md`, `RIG.md` and `ANIMATION.md`. |
| `pbr-materials` | Assigning materials to mesh parts, tuning material recipes, baking and reading the PBR maps, or setting runtime tints. |
| `mesh-references` | You need front or side reference images: from the user, a licence-safe source, or generated. |
| `mesh-hill-climb` | You are improving a mesh in scored rounds against references. |
| `mesh-critique` | You are judging your own renders without a reference, or ending any art stage (`GATES.md`). |
| `hard-surface-weapons` | You model a firearm, a weapon attachment, or another machined prop: references, scale, prisms and lathes, rails, attachment slots. |
| `session-retro` | At the end of every session that used these tools. |

Future engine skills (scenes, lighting) go in sibling folders. Knowledge true of one common kind of asset (humanoids) goes in its own skill, so a session loads it only for that kind.

Every session that uses the mesh tools loads `mesh-editing` before its first edit, and ends with `session-retro`. When a session teaches something, change the skill in the same small PR as the tool change that it prompted, or in the next one.
