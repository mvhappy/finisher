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
- cargo test -p fin-media -p fin-core: pass. cargo test -p fin-workers --features test-hooks --test media_look: 32 pass.
- cargo test -p fin-node --features test-hooks: pass except media_matte_sweep (pre-existing, case-insensitive FS).
- vitest jobhost.test.ts: 24 pass, 1 skip. pnpm gates: 57 pass. pnpm regen: core-types byte-identical.
