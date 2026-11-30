# p5-7f-t14-advisory-lapse

Goal: #980 review fixes 1-4 (advisory lapse on registry revocation, install identity after verify, parse the hashed manifest bytes, spec 6.5 crash loops as built).

Status: fixes, tests and spec committed; tests not yet run (the host's heavy lock never came free).

Next step: from the repo root (root vitest config loads the test-hooks addon), `CARGO_TARGET_DIR=~/.cache/fin-targets/lane-p5 CARGO_BUILD_JOBS=3 heavy pnpm exec vitest run --maxWorkers=3 apps/finisherd/test/plugins-hooks apps/finisherd/test/plugins-tree-hash.test.ts apps/finisherd/test/plugins-crash-loop apps/finisherd/test/hooks-`; fix anything red.

Blockers/questions: none.

Last verification: `pnpm --filter finisherd typecheck` exit 0; `node scripts/gates.mjs` all 62 passed (with the fixes applied).
