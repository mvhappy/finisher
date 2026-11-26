# l4-482-attach-job

## Goal
#482: `attach` names a helper's job as `start` names a worker's, so the helper's
progress/error/result about it are accepted; any other job stays `otherJob`.

## Status
- Fix in `Host::send` (fin-jobhost); tests in fin-jobhost, fin-workers host_sandbox, finisherd helpers.test.ts.

## Next step
- Coordinator review and merge into sp4c-edit-breadth; close #482 after the merge.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-jobhost -p fin-jobs: 79 passed; clippy -D warnings (fin-jobhost, fin-jobs, fin-workers): clean.
- FIN_REQUIRE_LANDLOCK=1 cargo test -p fin-workers --test host_sandbox: 7 passed.
- FIN_REQUIRE_LANDLOCK=1 vitest apps/finisherd/test/jobs/helpers.test.ts: 9 passed; check-typecheck: 0.
