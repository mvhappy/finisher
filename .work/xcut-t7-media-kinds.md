# xcut-t7-media-kinds

## Goal
Arch-registries plan Task 7 (#230): one descriptor per media job kind, generated kind tables.

## Status
- Refactor done: descriptors in fin-media/src/jobs/kinds/, emitter scripts/registries/media-kinds.mjs.
- fin-media -> fin-jobs edge refused by check-crate-deps (fin-wasm, fin-audio): fin-node makes the rows.
- Pins deleted (Step 6); not merged into sp4c (by instruction).

## Next step
- Task 8 (finisherd per-kind registration), separate branch.

## Blockers/questions
- l4-224 merge: its `media.probe` becomes `kinds/probe.rs` (NAME media.probe, VERSION 1, ORDER 35,
  MediaProbeParams; CHECK = check + check_submitted of `file`); drop its params.rs/export_schema
  hunks; worker KINDS/arm as `(k::probe::NAME, k::probe::VERSION) => media_probe::run(...)`.
- fu-84 merge: add "test.qos" to OTHER_JOB_KINDS in names_jobs.rs (list re-indented here).

## Last verification
- See the PR/report: cargo tests, vitest jobhost, pnpm gates.
