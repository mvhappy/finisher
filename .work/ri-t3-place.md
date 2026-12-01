# ri-t3-place: remote ingest Task 3, placement into sources/ (#954, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 3 (Batch A): fin-probe
`ingest_place.rs` + `place_at.rs` (handle-relative write-once place), fin-node
`ingest/finish.rs` (`ingestFinish`, `ingestPlacedName`, `ingestSweepTemps`), tests, `.d.ts`.

## Status
- On integration (#953 merged in). Task 3 complete; Codex review rounds 1 and 2 resolved
  (fixed, or rejected with reasons recorded by L3); Windows fixes from p3b's runs in.

## Next step
- Codex re-review of c1597ad4f; p3b's Windows run at c1597ad4f. Then `land submit` (by L3).

## Blockers/questions
- None. The t3code heavy lock is starved by land checks: builds run on pc-worker.

## Owed
- Real macOS row (case-insensitive APFS, `renameatx_np`) and a real SMB/exFAT mount: Task 12.
- Windows run at c1597ad4f (p3b).

## Last verification
- c1597ad4f on pc-worker: fin-probe ingest_place 32, fin-node ingest 2+11+34+3, fin-store place
  pass; clippy with/without test-hooks, fmt, build:test, vitest 8, regen x2 (no diff), gates
  --fast all clean. Windows-target clippy of fin-probe clean at 1f9ab9c85.
