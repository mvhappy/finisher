# l4-land-check

Goal: scripts/land-check.sh for the merge queue: gates, golden-schema check, affected cargo/wasm/vitest tests (land-plan.mjs), < 10 min warm on the queue machine.

## Status
- Review findings 1-14 and the re-check (script import closure, stale test list, font-cache race, wasm32 incremental prune, clippy inputs) fixed; default members built once as CI does (land-rust-tests.mjs), selected binaries run beside vitest; release incremental measured (no gain), off.
- Measured (queue machine, warm): docs 1m24s-3m50s; fin-wasm-only 9m10s; TS-only 18m20s; fin-core 79m11s; cold 115m18s.

## Next step
- Owner: LAND_TIMEOUT (fin-core ranges take ~80 min) and whether to shard vitest or run fin-core landings on a faster host.
- After that: land as before, `land-runner --once`, enable the service (left disabled for the maintenance).

## Blockers/questions
- Integration red under the check: #849 (plugin host, command registry, envelope, host_common, public_api, schema-9 test fixtures); #859 lease tests flake under load.

## Last verification
- node --test scripts/land-*.test.mjs scripts/check-golden-schema.test.mjs: 48 pass; shellcheck clean; check-file-size ok; plan mode on output-conventions-lists.mjs, walk.mjs.
