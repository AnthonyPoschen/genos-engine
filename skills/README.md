# Genos Engine agent skills

Skills for agents that use the Genos Engine through its MCP tools and command-line tools, in a game project or in this repository. The entry point is `genos-engine/SKILL.md`; it routes to the others. Each folder holds one skill: a `SKILL.md` with `name` and `description` frontmatter, plus any helper files it names.

The repository root is the plugin root, so the same folder installs in Claude Code (`.claude-plugin/`) and Cursor (`.cursor-plugin/`). The plugin version is the engine version in `editor/Cargo.toml`. Bump both together at each engine release.

| Skill | Use it when |
|---|---|
| `genos-engine` | **Always first.** Any work with the Genos Engine. It routes to the skills below; its `LAYOUT.md` says where a project's assets go and how to describe them. |
| `mesh-editing` | Any session that edits a mesh through `mesh.doc_*`. Load it first. |
| `humanoid` | Building, rigging, weighting or animating a humanoid character. Load it with the mesh skills; it routes to `MESH.md`, `RIG.md` and `ANIMATION.md`. |
| `pbr-materials` | Creating [PBR textures with AI or a bake](pbr-materials/WORKFLOW.md), adding [high-detail ground](pbr-materials/TERRAIN.md), choosing finishes, troubleshooting maps or setting runtime tints. |
| `mesh-references` | You need front or side reference images: from the user, a licence-safe source, or generated. |
| `mesh-hill-climb` | You are improving a mesh in scored rounds against references. |
| `mesh-critique` | You are judging your own renders without a reference, or ending any art stage (`GATES.md`). |
| `hard-surface-weapons` | You model a firearm, a weapon attachment, or another machined prop: references, scale, prisms and lathes, rails, attachment slots. |
| `session-retro` | At the end of every session that used these tools. |

Future engine skills (scenes, lighting) go in sibling folders. Knowledge true of one common kind of asset (humanoids) goes in its own skill, so a session loads it only for that kind.

Every session loads `genos-engine` first, loads `mesh-editing` before its first mesh edit, and ends with `session-retro`. Rules for changing the engine itself (rubric, tests, pull requests) are in the repository's `AGENTS.md`, not in these skills, so the skills stay usable in a game project. When a session teaches something, change the skill in the same small PR as the tool change that it prompted, or in the next one.
