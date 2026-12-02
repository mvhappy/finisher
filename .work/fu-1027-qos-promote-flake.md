# fu-1027-qos-promote-flake

Goal: #1027 — qos-promote tests hold `test.qos`/`test.helper` on a test-controlled gate (`releaseFile`), no run time as a window.

Status: cccf427c9 reviewed LAND (Codex, grade A). Merged `origin/sp4c-edit-breadth` (`b195aa33a`) in `c9c74c1f6` (lane gem on pc-worker) and re-verified under `heavy`.
- Merge resolution:
  - `crates/fin-jobs/src/test_kinds.rs`: kept integration's `wait_ms: Option<u64>` (120 s default doc) alongside `release_file`.
  - `crates/fin-workers/src/test_family/kinds.rs`: kept `p.wait_ms.unwrap_or(120_000)` and `!released(ctx, gate)` loop condition.
  - Generated files (`packages/core-types/schema/fin-core.schema.json`, `packages/core-types/src/generated/index.ts`, etc.): regenerated via `pnpm regen --merge`.

Next step: ready for orch review and land submit (not submitted); close #1027 after landing.

Blockers/questions: none.

Last verification (lane gem, pc-worker, under `heavy` with `CARGO_BUILD_JOBS=4 FIN_GATES_JOBS=4`):
- `FIN_STRICT_TIMING=1` `apps/finisherd/test/jobs/qos-promote.test.ts` 10×: 10/10 passed (9/9 tests each run).
- `apps/finisherd/test/jobs/`: 30/30 files passed (327 passed, 2 skipped).
- `cargo fmt --all`: clean.
- `pnpm gates`: all 66 passed.
