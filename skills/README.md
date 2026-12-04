# Genos Engine agent skills

Skills for agents that drive the engine through its MCP tools. Each folder holds one skill: a `SKILL.md` with `name` and `description` frontmatter, plus any helper files it names.

The repository root is the plugin root, so the same folder installs in Claude Code (`.claude-plugin/`) and Cursor (`.cursor-plugin/`). The plugin version is the engine version in `editor/Cargo.toml`. Bump both together at each engine release.

| Skill | Use it when |
|---|---|
| `mesh-editing` | Any session that edits a mesh through `mesh.doc_*`. Load it first. |
| `mesh-references` | You need front or side reference images: from the user, a licence-safe source, or generated. |
| `mesh-hill-climb` | You are improving a mesh in scored rounds against references. |
| `mesh-critique` | You are judging your own renders, region by region against a detail checklist. |
| `session-retro` | At the end of every session that used these tools. |

Which grade checks are trusted for what, how trust is earned (labelled controls, injected faults, dose-response) and why scores only decide keep-or-revert: `docs/systems/mesh-grading.md`.

Future engine skills (scenes, lighting, rigging, animation) go in sibling folders.

Every session that uses the mesh tools loads `mesh-editing` before its first edit, and ends with `session-retro`. When a session teaches something, change the skill in the same small PR as the tool change that it prompted, or in the next one.
