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
- C: `protect_server_data` no longer makes or requires `events/`, `agent-traces/`; a journal that
  makes one while the server runs covers it at once (fin-journal `prepare_dir`, fin-node passes
  `protect_journal_folder` on Windows; review blocker 1).

## Next step
- p3b's Windows PC run (c15886, at 0d3d18350; rerun for the prepare_dir commit): clippy, tests.
- Then land; then a 3-OS GitHub run.

## Blockers/questions
- None.

## Last verification
- Linux at the code commit a908634cf+: vitest 97 files 1532/0 (17 skipped); red first for the 6 new
  tests; test:gates 1397/0; cargo test fin-sandbox/-registry/-codecs ok (fin-workers lib run cut
  off by the time limit); fin cli_online/library/project_list/diagnostics_online 53/0; clippy
  linux -D warnings clean; fmt clean; finisherd tsc clean.
- Not run: clippy x86_64-pc-windows-msvc (this host has no MSVC C toolchain: aws-lc-sys, codecs).
