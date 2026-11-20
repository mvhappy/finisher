# sp7g-c7-note

## Goal
Plan 7G Task 7 (Decision 17): `fin note <text>|-` and the `note` node (`agent.note`, session principals
only). Carries Task 6 (`fin context`, `fin budget`; reviewed, `.work/sp7g-c6-context.md`). Landing: #369.

## Status
- Design A-D implemented and recorded (plan Task 7 "Design (2026-11-20)" lines, Decision 17 amended,
  spec 7 §11.2 note): `agent.note {projectId, text}` (`resolve: PROJECT`, PROJECT_NOT_FOUND on another
  project); no journal change; rule `project.read`, no `kinds`; note file through fin-node
  `createBeneath` (fin-probe `create.rs`), no unlink by path on a failed append.
- Owner decision (2026-11-20): a note with no active run goes to the latest run; a session that never
  had a run is `INVALID_REQUEST {reason: noRun}` (tested in `note_when_idle`).
- `createBeneath`'s Windows and macOS paths compile by cfg only; run on Linux only.

## Next step
- Coordinator: full set incl. `sandbox:suite` (Task 6 never ran it), Windows/macOS CI for
  `create_beneath`, re-review, land last.
- Optional, not done: subscribe before the write for live `agent.watch` delivery.

## Blockers/questions
- none

## Last verification
- 41c2ec04: cargo test --workspace, clippy -D warnings, registry, pnpm test 5795 passed, gates 42/42,
  pnpm e2e, pnpm sandbox:suite (8 suites ok) all green; fin-probe `cargo check` for Windows ok
  (macOS not checkable here: blake3's C build needs a cross compiler).
