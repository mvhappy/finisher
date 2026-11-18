# sp6e-i — 6E Batch I, Tasks 24–25 (issues #138, #139)

## Goal
- T24: an agent's/MCP's `tx.commit` cannot record an asset path outside its roots.
- T25: the server's vetted-originals record (control DB), probe ledger, unconfined stamp.

## Status
- T24: the commit half was already closed by CTRL-9 (`5cb91a8c`, resolver `txPaths`) before
  this batch, so the plan's three "fails today" rows pass before the change. T24 adds the named
  pins and the `PATH_OPS` op table (`chain/resolve.ts`); resolver name kept as `txPaths`.
- T25: `media/vetted.ts` + control chain `media` 0001; ledger filled in `handlers-asset.ts`
  (asset.probe's handler), consumed after `tx.commit` in `handlers.ts`; rows dropped by the
  registry's `onCommitted` (`media/wiring.ts`); stamp in `runtime-engine.ts` `ensureLive`.

## Next step
- Fresh review of T24+T25, then merge integration in and land (coordinator).

## Blockers/questions
- #247 (owner, before Task 27): all-projects agent/MCP credentials have no path roots and get vetted.
- Review fixes 2-4 (live unconfined = now, replay keeps the row, asset.update in PATH_OPS):
  vitest rerun pending under the VM lock.
- Plan wording: "the project folder holds neither the path nor the fingerprint" cannot hold
  (the model's `asset.add` keeps both); the test pins that the record itself is not there.

## Last verification
- 2026-11-18 23:35 CET, VM: vitest chain-asset-paths + media-vetted 12 passed, 1 skipped
  (asset.update row, waits on 7G Task 9); `cargo test -p fin` all suites ok (agent_paths 7/7).
- `tsc --noEmit -p apps/finisherd`: clean.
