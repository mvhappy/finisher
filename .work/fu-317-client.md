# fu-317-client

Goal: fix #563, #564, #565, #566 (D49 Tasks 1 and 5 follow-ups: skew scripts, browser RPC client).

Status: all four fixed test-first, one commit each; not merged.

Next step: review, then merge into sp4c-edit-breadth; close the four issues citing the merge commit.

Blockers/questions: none. #566 (3) Ping not added (header says so); a heartbeat would be a new issue if wanted.

Last verification (2026-11-23):
- node --test scripts/check-skew-pin.test.mjs scripts/build-skew-client.test.mjs: 17 + 16 pass.
- vitest test/ws-client.test.ts test/wire.test.ts (@finisher/preview): 37 pass; tsc -p tsconfig.build.json clean.
- scripts/gates.mjs node steps: 38 pass; check-registry (cargo run) and cargo steps not run.
