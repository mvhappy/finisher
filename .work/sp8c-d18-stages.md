# sp8c-d18-stages

## Goal
8C Task 18: a library stage per analyzer and the `transcripts` catalog extension (plan 8C, Task 18, Decision 21).

## Status
- Done and ticked: stages, catalog extension, 5D additions, review fixes (B1, B2, optional 1-7).
- Re-check fixes done (O2, O7, findings 1-5), each test first; merged `origin/sp4c-edit-breadth` (3e4af0a29).

## Next step
- Review and landing (lane p3b).

## Blockers/questions
- None. `cargo test -p fin-errors` `job_codes` fails on integration alone (reported to its owner; not this branch).

## Last verification
- 6879de1b9: tsc pass; vitest analysis-*, library/, plugins-calls*, plugins-lifecycle, plugins-bundled*, analysis-models* 484/484; `cargo test -p fin-errors --no-fail-fast` only `job_codes` fails (base); `node scripts/gates.mjs` all 59 passed; `pnpm regen` no change.
