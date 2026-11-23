# fu-317-client

Goal: fix #563, #564, #565, #566 (D49 Tasks 1 and 5 follow-ups: skew scripts, browser RPC client).

Status: all four fixed test-first, one commit each; not merged.

Next step: re-check of the #564 mainline rule, then merge into sp4c-edit-breadth; close the four issues citing the merge commit.

Blockers/questions: none. #564: the last-commit rule runs only with --mainline (FIN_SKEW_PIN_MAINLINE=1), where HEAD's first-parent chain is integration; wiring it into CI for integration pushes belongs to client-gates Task 7 (becomes an issue at merge). #566 (3) Ping not added (header says so); a heartbeat would be a new issue if wanted.

Last verification (2026-11-23):
- node --test scripts/check-skew-pin.test.mjs scripts/build-skew-client.test.mjs: 37 pass (check-skew-pin + build-skew-client).
- vitest test/ws-client.test.ts test/wire.test.ts (@finisher/preview): 37 pass; tsc -p tsconfig.build.json clean.
- scripts/gates.mjs node steps: 38 pass; check-registry (cargo run) and cargo steps not run.
