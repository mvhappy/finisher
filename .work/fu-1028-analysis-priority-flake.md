# fu-1028-analysis-priority-flake

Goal: #1028 — analysis-stage tests hold the caught analysis on a test-released gate, not a timed sleep.

Status: Verified green on pc-worker by lane gem (handed over from lane c); ready for orch review and land.
- Audited fix: `holding(name)` in `analysis-stage-rig.ts` replaces all three timed `sleeping()` windows
  in `analysis-stage.test.ts` (`disable_mid_job_spends_no_attempt`, `reregister_resumes_rows`, and
  finding 5); probe `held()` in `probe/main.mjs` watches the probe dir with `fs.watch` + `existsSync`
  (no `Date.now() + ms` deadline, no 50 ms poll, waits on the release condition rather than time).
- Merged current `origin/sp4c-edit-breadth` (`b195aa33a`, clean, no generated conflicts).

Next step: orch reviews and submits to land.

Blockers/questions: none.

Last verification (pc-worker, all under `heavy`, `CARGO_BUILD_JOBS=4 FIN_GATES_JOBS=4`):
- `fin-node` `build:test`: ok.
- `FIN_STRICT_TIMING=1` `apps/finisherd/test/analysis-stage.test.ts` 10×: 10/10 passed (30/30 tests each).
- Other 18 `apps/finisherd/test/analysis-*.test.ts` files (`--maxWorkers=3`, `TMPDIR=/tmp`): 18/18 passed (160/160 tests).
- `pnpm gates`: 66/66 passed (including `check-test-waits` and `check-commit-messages`).
