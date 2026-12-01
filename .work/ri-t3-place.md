# ri-t3-place: remote ingest Task 3, placement into sources/ (#954, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 3 (Batch A): fin-probe
`ingest_place.rs` + `place_at.rs` (handle-relative write-once place), fin-node
`ingest/finish.rs` (`ingestFinish`, `ingestPlacedName`, `ingestSweepTemps`), tests, `.d.ts`.

## Status
- On integration: #953 landed (df0aee23a), merged in.
- Tests and implementation written; first run waits on the host build slot.

## Next step
- Write `crates/fin-probe/tests/ingest_place.rs` and the fin-node finish tests; see them fail.

## Blockers/questions
- None.

## Owed
- macOS and Windows rows (case-insensitive volumes, `renameatx_np`, `NtSetInformationFile`
  rename): Task 12 and lane p3b's Windows PC.

## Last verification
- None yet.
