# arch-317-client-path (#317, arch D49, Task 2: the headless client-path run, stage 1)

## Goal
`packages/preview/harness/specs/client-path.spec.ts`: connect, open by id, subscribe (ops and patches), three own edits and one by `fin`, state = fresh snapshot, frame plans = server's, a dropped socket survived; steps in `gate-steps.json`.

## Status
- Implemented: spec, `client-path.ts`, `project.ts`, `gate-steps.json`, fixtures (`projectRoot`, `fin`, `call`), harness build (`rootDirs`, scratch out dir), spec notes (README, media §12, control-plane §9).
- Electron macOS / Windows rows: pending: routed to the Mac / Windows streams by the coordinator.

## Next step
- Run the verification below that was left undone (disk), then land into `sp4c-edit-breadth`.
- Review fix 5 (move `rootDirs` into `tsconfig.harness.json` only) not done: the typecheck gate runs `tsc -p packages/preview` alone, and the spec reaches `client-path.ts`'s `./rpc/…` imports through `harness.ts`, so the shared config needs `rootDirs`. Moving it would need the gate to check the harness config too (a gate change, owner's call).

## Blockers/questions
- Review fixes (2026-11-23): harness run, preview vitest and the preview build not run: disk fell to 18 GB free (< 25 GB) during the fin-node build, from other agents' builds (this lane's target dir is 3.7 GB). `pnpm --filter @finisher/preview build` had failed at its wasm step; cause not looked into.
- Plan's command `harness -- client-path` runs every spec (pnpm passes the `--` on); use `harness client-path` (README says so).

## Last verification
- Review fixes (2026-11-23, Linux): `node scripts/gates.mjs` all 53 passed; `tsc -p packages/preview` and `-p packages/preview/tsconfig.harness.json` clean; `node --test scripts/build-wasm.test.mjs` 8 passed, 5 skipped; release `fin` and `make_fixture` built.
- Before the review fixes (2026-11-23, Linux, Chromium + both Electron shells):
- Red (2.1): all three shells fail at `connect`: `window.__harness.clientPath` undefined.
- Stub reds (review fix 4, page step no-op, Chromium): connect clientRange undefined; open listed undefined; subscribe epoch undefined; edit applied undefined; state hash not a string; frame frames undefined; resync 60 s no snapshot after epoch 1; close errors undefined.
- Mutations (2.3, Chromium), each red at its own step: v1-only offer → connect PROTOCOL_MISMATCH; unknown id → open PROJECT_NOT_FOUND; patches with generation n+1 → subscribe generation differs; one record dropped in the page → edit no applied event of rev 3 at epoch 1; 4th edit applied twice → state rev 6 ≠ 5; another time's plan → frame plan at 0 differs; branch `alt` (start trimmed) → frame plan at 0 differs; tickets never released → resync 60 s no snapshot.
- 2.5: `pnpm --filter @finisher/preview harness client-path` 3× in a row: 3/3 shells passed each time; once under load (12 `yes` burners, load avg 14–20): 3/3 passed. `node scripts/gates.mjs`: all 53 passed. `node --test scripts/build-wasm.test.mjs` passed (build-preview changed). `tsc -p packages/preview` clean.
