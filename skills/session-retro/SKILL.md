---
name: session-retro
description: Use at the end of every session that drove genos-engine tools, live or in a cloud agent. Write a compact retro, then turn it into skill text changes and tool or parameter changes, each scored on calls needed and on evaluated quality before and after.
---

# Session retro

## Write it (five lines or fewer per heading)

- **Where a skill misled:** the skill, the line, what happened instead.
- **Wasted calls:** the step, how many calls it took, how many it should have taken.
- **Missing or awkward tools:** a command or parameter you wanted, and the workaround you used.
- **Scores:** the first and last values of each metric in the session.
- **Gates that lied:** each check that passed while the fault was visible, what it measured, and what it should measure. Add the fault to [mesh-critique/GATES.md](../mesh-critique/GATES.md) section 4.

## Feed two loops

1. **Skill text.** Edit the SKILL.md that misled you, or add the pitfall to the skill that owns that step. Keep the advice general enough to reuse, and include the concrete case.
2. **Tools.** In a game project, record the missing or wrong command or parameter, with the workaround you used, and report it to the engine (an issue on the engine repository). In the engine repository, add or fix it with a test in a small pull request, update the tool description in `crates/debug/src/commands.rs` and the system doc, as `AGENTS.md` says.

## Score each change

For each change, record:

- the calls needed for the same task, before and after;
- the measured fault and matching before and after views. Use silhouette IoU for outlines only. For a joint, show the wireframe and fold count. For contact, record the sample count, penetrations and worst gap. Mark checks with no samples as untested.

Keep a change only if it cuts calls without lowering quality, or raises quality. Put the before and after in the pull request body, or in the issue.
