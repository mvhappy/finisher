# fu-228-win

## Goal
#228: the Windows failures of GitHub ci 46349833691 (425dbd6ca), groups G2, G2a/G2b/G3, B, C, D,
R1, R2, R4, R5, S3 of the lane's triage; R3, S1, S2, R6, R7, E, S4 out of scope.

## Status
- G1: covered by #870 (`canonicalServerData`); finisherd now resolves every compared or worker
  path with `realPathNative` (`src/real-path.ts`), jobs layer included, so a test's short server
  data no longer reaches a worker.
- Test roots: `vitest.config.ts` points TEMP/TMP at the long form on Windows
  (`test/support/long-tmp.ts`); Rust `real_tempdir` uses `dunce::canonicalize`.
- C: `protect_server_data` no longer makes or requires `events/`, `agent-traces/`.

## Next step
- Run the verification (vitest files, gates, cargo test, clippy linux + windows-msvc).
- Push; a 3-OS GitHub run decides what Windows still fails.

## Blockers/questions
- C: a journal folder made after start (recording turned on) is covered by the deny ACE only from
  the next start; before, start made it. Owner/lead: accept, or hook fin-journal's folder creation.

## Last verification
- finisherd tsc clean; cargo fmt --check clean (touched crates).
