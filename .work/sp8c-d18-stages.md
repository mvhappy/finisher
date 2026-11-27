# sp8c-d18-stages

## Goal
8C Task 18: a library stage per analyzer and the `transcripts` catalog extension (plan 8C, Task 18, Decision 21).

## Status
- Done and ticked: stages, catalog extension, 5D additions, `PluginTables.onChange`, `ModelsTag`, `analyzeOutcome` fix; merged `home/sp4c-edit-breadth`.
- Review fixes done (B1, B2, optional 1-7), each test first; As-built note updated.

## Next step
- Review and landing (lane p3b).

## Blockers/questions
- None.

## Last verification
- tsc pass; vitest analysis-*, library/, plugins-calls*, plugins-lifecycle, plugins-bundled*, analysis-models* 473/473; `cargo test -p fin-errors` pass; clippy pass; `node scripts/gates.mjs`: all 58 passed.
