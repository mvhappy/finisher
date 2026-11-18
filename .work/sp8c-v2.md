# sp8c-v2

## Goal
Land 8C Tasks 7, 10 and 13 (on top of Batch A, 14, 15a) on integration `sp4c-edit-breadth`.

## Status
- Tasks 7, 10 and 13 merged with review fixes; re-checks done (Task 10 tail rule and the
  Task 13 late-event fix applied after them).
- Integration merged in; `index.d.ts` at 600 lines; `fin-fetch` has its own CI test line.

## Next step
- Full set on this head (worker1), then fast-forward integration.

## Blockers/questions
- None.

## Last verification
- 2026-11-18: `cargo test -p fin-speech`, clippy, fmt; `check-ci-tests`, `check-file-size`: pass.
- Not yet: the full set; vitest `analysis-models.test.ts` (needs the fin-node build).
