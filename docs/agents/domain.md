# Domain docs

Read these files before you add a term or a decision.

- Read `CONTEXT.md` at the repository root.
- Read `docs/adr/` for a decision in the area you will change.
- Before you add a crate, a window, or a renderer, read `docs/architecture.md`.

This repository has one context. There is no `CONTEXT-MAP.md`.

## File structure

```text
/
├── AGENTS.md
├── CONTEXT.md
├── README.md
└── docs/
    ├── adr/
    ├── agent-rubric.md
    ├── agents/
    │   └── domain.md
    ├── engine/
    │   ├── assets.md
    │   ├── quality-settings.md
    │   └── settings-principles.md
    ├── architecture.md
    ├── lighting/ (GLOSSARY.md, RENAMES.md, research/)
    ├── VERIFY.md
    ├── systems/
    │   ├── README.md
    │   ├── input.md
    │   ├── asset-organization.md
    │   ├── window.md
    │   ├── scene.md
    │   ├── math.md
    │   ├── physics.md
    │   ├── core-networking/
    │   │   └── plan.md
    │   ├── world/
    │   │   └── plan.md
    │   ├── world-streaming.md
    │   ├── terrain.md
    │   ├── foliage.md
    │   ├── world-audio-occlusion.md
    │   ├── fracture.md
    │   ├── physics/
    │   │   └── plan.md
    │   ├── renderer.md
    │   ├── ui.md
    │   ├── lighting/ (README.md, debug-standard.md, experiments/)
    │   ├── gi-design.md
    │   ├── fog-and-volumetric-lighting-design.md
    │   ├── loading.md
    │   ├── audio.md
    │   ├── audio-design.md
    │   └── scripting.md
    ├── goals/
    │   └── mvp-scene.md
    └── references/
        └── breaking-point.md
```

## Vocabulary

Use the terms in `CONTEXT.md`. When a definition lists `_Avoid_`, use the defined term.

## ADR conflicts

When a change conflicts with an ADR, name that ADR. Do not override an ADR in silence.
