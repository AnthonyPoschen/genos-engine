# Mesh kernel commands

Native `mesh_doc_command` names are listed by dispatcher family. Each file holds the registry rows for that family and the command notes that used to live in one paragraph of [mesh-kernel.md](../mesh-kernel.md).

| Family | Commands |
| --- | --- |
| [groups](groups.md) | 1 |
| [surface](surface.md) | 8 |
| [parts](parts.md) | 15 |
| [retopo](retopo.md) | 2 |
| [bake](bake.md) | 2 |
| [rig](rig.md) | 13 |
| [fit](fit.md) | 3 |
| [clips](clips.md) | 4 |
| [sculpt](sculpt.md) | 9 |
| [inspect](inspect.md) | 11 |
| [select](select.md) | 105 |
| [links](links.md) | 8 |

## Dispatch notes

A list of reads changes nothing and moves no revision. A command with `quiet: true` runs as usual and its place in `replies` is `{}`, so a long list returns only the replies the agent reads. The reply for a change is its `Change`: the ids added and removed, which the journal entry sits beside. A list of more than 64 ids comes as `{count, ranges}`, each run of consecutive ids as `[first, last]`.
