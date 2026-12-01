# ri-t3-place: remote ingest Task 3, placement into sources/ (#954, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 3 (Batch A): fin-probe
`ingest_place.rs` + `place_at.rs` (handle-relative write-once place), fin-node
`ingest/finish.rs` (`ingestFinish`, `ingestPlacedName`, `ingestSweepTemps`), tests, `.d.ts`.

## Status
- On integration (#953 merged in). Task 3 complete; Codex review rounds 1 and 2 resolved
  (fixed, or rejected with reasons recorded by L3); Windows fixes from p3b's runs in; re-review 3's
  three items fixed (L3 checks the diff, no further Codex round).

## Next step
- p3b re-runs fin-probe ingest_place on Windows at c6c3b310f; L3 checks the diff, then
  `land submit` (by L3).

## Blockers/questions
- None. The t3code heavy lock is starved by land checks: builds run on pc-worker.

## Owed
- Real macOS row (case-insensitive APFS, `renameatx_np`) and a real SMB/exFAT mount: Task 12.
- Windows fin-probe ingest_place at c6c3b310f (p3b).

## Last verification
- c1597ad4f on pc-worker: fin-probe ingest_place 32, fin-node ingest 2+11+34+3, fin-store place
  pass; clippy with/without test-hooks, fmt, build:test, vitest 8, regen x2 (no diff), gates
  --fast all clean. c6c3b310f: fin-probe ingest_place 33/33 on pc-worker;
  Windows-target (gnu) and Linux clippy of fin-probe with test-hooks clean, fmt clean.
