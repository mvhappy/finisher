# sp8c-d18-stages

## Goal
8C Task 18: a library stage per analyzer and the `transcripts` catalog extension (plan 8C, Task 18, Decision 21).

## Status
- Done and ticked: stages, catalog extension, 5D additions, `PluginTables.onChange`, `ModelsTag`, `analyzeOutcome` fix; merged `home/sp4c-edit-breadth`.

## Next step
- Owner review and landing.

## Blockers/questions
- Open (in the As-built note): a `default: false` stage runs in libraries with no `stages` list once its models are ready (5D `forLibrary`).

## Last verification
- tsc pass; vitest analysis-*, library/, plugins-calls(-analysis), plugins-lifecycle, plugins-bundled*, plugins-registries 480/480; clippy pass; `node scripts/gates.mjs`: all 58 passed.
