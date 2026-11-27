# l4-land-check

Goal: scripts/land-check.sh for the merge queue: gates, golden-schema check, affected cargo/wasm/vitest tests (land-plan.mjs), < 10 min warm on worker2.

## Status
- land-plan.mjs, check-golden-schema.mjs (+ node --test suites), land-check.sh, README "Landing" paragraph: done, pushed.
- Golden check verified on the real 11 -> 12 bump (3510b7892 flags fonts.json; 3cbf7aeca passes) and every earlier bump merge.
- Measured (worker2, warm target dir): docs 1m22s; fin-wasm golden 2m21s (6m03s first time for that -p set); TS-only (a7883d907) 27m31s; fin-core range ~84 min estimated (compile 25m + test runs ~45m).
- 10-min target met only for docs and fin-wasm-only; fin-core exceeds land-runner's 45m timeout.

## Next step
- Independent review (claudeAgent_olhapi_oleh) not run yet; then land as before, `land-runner --once`, enable the service (left disabled for the maintenance).
- Owner decision on cutting time (see PR/report): build all default members once and run only the selected test binaries, release incremental, faster host, vitest sharding, timeout.

## Blockers/questions
- Integration tip is red under the check: #797 (fin catalogue_details), #849 (plugin host / command registry vitest + fin-registry search_requires).

## Last verification
- node --test scripts/land-plan.test.mjs scripts/check-golden-schema.test.mjs: 16 + 5 pass; shellcheck clean; pnpm test:gates 982 pass (land-measure clone).
