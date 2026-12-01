# ri-t3-place: remote ingest Task 3, placement into sources/ (#954, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 3 (Batch A): fin-probe
`ingest_place.rs` + `place_at.rs` (handle-relative write-once place), fin-node
`ingest/finish.rs` (`ingestFinish`, `ingestPlacedName`, `ingestSweepTemps`), tests, `.d.ts`.

## Status
- On integration (#953 landed, merged in). Implementation and tests written.
- Codex review of 1e69ec989 (FIX): H1, H2, H3, Low fixed at 8db72d039 (tests first at
  0cd59fe48); M (sweep TOCTOU in `tree::remove_beneath`) rejected as harmless, reason on
  `sweep_temps`.

## Next step
- Read the pc-worker run (red at 0cd59fe48, green + clippy at 8db72d039); fix what fails.
- Then `pnpm regen` twice, `node scripts/gates.mjs --fast`, the JS binding test.

## Blockers/questions
- The t3code heavy lock is starved by land checks: builds run on pc-worker.

## Owed
- macOS and Windows rows (case-insensitive volumes, `renameatx_np`, the NT rename): Task 12
  and lane p3b's Windows PC.

## Last verification
- 51b69127d: fin-probe ingest_place 26/29 under heavy; the 3 failures fixed since.
