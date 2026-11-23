# arch-317-client-path (#317, arch D49, Task 2: the headless client-path run, stage 1)

## Goal
`packages/preview/harness/specs/client-path.spec.ts`: connect, open by id, subscribe (ops and patches), three own edits and one by `fin`, state = fresh snapshot, frame plans = server's, a dropped socket survived; steps in `gate-steps.json`.

## Status
- Implemented: spec, `client-path.ts`, `project.ts`, `gate-steps.json`, fixtures (`projectRoot`, `fin`, `call`), harness build (`rootDirs`, scratch out dir), spec notes (README, media §12, control-plane §9).
- Electron macOS / Windows rows: pending: routed to the Mac / Windows streams by the coordinator.

## Next step
- Review (Batch 1, Codex), then land into `sp4c-edit-breadth`.

## Blockers/questions
- Integration moved 117 commits since the branch point; `git merge-tree` against it is clean (no merge done here).
- Preview vitest not run: its global setup starts a fin-node test-hooks build and the disk was at 19 GB free (< 25 GB floor); no `src/` file changed.
- Plan's command `harness -- client-path` runs every spec (pnpm passes the `--` on); use `harness client-path` (README says so).

## Last verification (2026-11-23, Linux, Chromium + both Electron shells)
- Red (2.1): all three shells fail at `connect`: `window.__harness.clientPath` undefined.
- Stub reds (review fix 4, page step no-op, Chromium): connect clientRange undefined; open listed undefined; subscribe epoch undefined; edit applied undefined; state hash not a string; frame frames undefined; resync 60 s no snapshot after epoch 1; close errors undefined.
- Mutations (2.3, Chromium), each red at its own step: v1-only offer → connect PROTOCOL_MISMATCH; unknown id → open PROJECT_NOT_FOUND; patches with generation n+1 → subscribe generation differs; one record dropped in the page → edit no applied event of rev 3 at epoch 1; 4th edit applied twice → state rev 6 ≠ 5; another time's plan → frame plan at 0 differs; branch `alt` (start trimmed) → frame plan at 0 differs; tickets never released → resync 60 s no snapshot.
- 2.5: `pnpm --filter @finisher/preview harness client-path` 3× in a row: 3/3 shells passed each time; once under load (12 `yes` burners, load avg 14–20): 3/3 passed. `node scripts/gates.mjs`: all 53 passed. `node --test scripts/build-wasm.test.mjs` passed (build-preview changed). `tsc -p packages/preview` clean.
