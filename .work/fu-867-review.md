# fu-867-review

Goal: fix the post-landing Codex review findings of 80c8e5da0 (fin-node addon copy) and 0acf67d27 (analysis-stage test) (#867).

## Status
- Addon stamp records source dev+ino+ctime and destination ino; stamp written only when the output is this run's own copy.
- Windows rename over a loaded addon: one byte compare; identical is stamped, different fails clearly.
- Exact temp-name sweeping (addon, stamp, workers); stamp temp cleaned in finally.
- reregister_resumes_rows asserts the caught job ended cancelled.

## Next step
- Run `pnpm vitest run apps/finisherd/test/analysis-stage.test.ts` (with CARGO_TARGET_DIR set).
- Merge origin/sp4c-edit-breadth, `pnpm install --frozen-lockfile` (Node 26.13.1), then `node scripts/gates.mjs` and `pnpm test:gates` at the merged tip; push.
- Lane c reviews and merges into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- `node --test scripts/fin-node-addon-copy.test.mjs scripts/land-check-rerun.test.mjs`: 39/39 pass.
- build:test cold: copied, stamp destIno = output ino. Warm: no copy (same ino and mtime). fin-core comment edit: copied (new ino; same size), reverted.
- analysis-stage vitest: not run. It was stopped during its addon build, because the run lacked CARGO_TARGET_DIR and was cold-building into the checkout on an overloaded host. Moved to another machine.
- gates and test:gates: not run here (moved).
