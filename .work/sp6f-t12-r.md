# sp6f-t12-r: graphic asset capability URLs (6F Task 12), rebuilt on sp6f-r

## Goal
`media.url {projectId, asset, branch?}` serves graphic asset originals through capability URLs;
this branch carries review rounds 3 and 4, cherry-picked onto `sp6f-r` (no merge of the old base).

## Status
- Round 3 cherry-picked; round 4 fixes (late handles closed, throwing mint answered, no refusal
  log past the deadline, unreachable late-file branch removed, real `waitedMs`) verified.

## Next step
- Re-review round 4, then land on `sp6f-r`.

## Blockers/questions
- None.

## Last verification
- Round 4: fin-node `build` and `build:test`, finisherd typecheck pass; `asset-url.test.ts` 27/27
  in 3 runs. Each round 4 test fails with its src hunk reverted (late original, late stage, mint
  throws, late failure logged, `waitedMs` 0). File-size and commit-message gates pass.
