# gem-1061-storage-commit-flake

Goal: #1061, storage.test.ts without wall-clock latency bounds, review blockers 1-3 fixed.
Status: guards proven against their regressions; storage.test.ts green 10x under FIN_STRICT_TIMING=1.
Next step: review and land (land submit not run yet).
Blockers/questions: none.
Last verification (2026-12-03, under heavy):
- export I/O under the store mutex: "the commit did not answer within 8000 ms" after 10.9 s; whole file 1 failed, 35 passed (no cascade)
- 250 ms park on Busy: "256 short calls did not answer within 8000 ms" after 8.4 s
- no cancel in stop_seed_rebuild: "expected 'built' to be 'cancelled'" after 63.6 s
- storage.test.ts with FIN_STRICT_TIMING=1: 10/10 runs, 36/36 tests each
- pnpm gates: all 66 passed
