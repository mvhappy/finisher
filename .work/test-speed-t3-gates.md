# test-speed-t3-gates

## Goal
Test-speed Task 3 (#853): `pnpm gates` runs its read-only node checks in parallel; cargo steps
and every check that spawns cargo stay serial; typecheck runs alone; output and summary as before.

## Status
- `scripts/gate-runner.mjs`: scheduler (pool / serial lane / alone), `FIN_GATES_JOBS` override.
- `scripts/gates.mjs`: steps marked `ro(...)` (pool) or `{ alone: true }` (typecheck).
- Pool membership audited: each check run alone under a `cargo` PATH shim and an mtime scan.

## Next step
- Lane coordinator: review and land into the integration branch; close #853 after the merge.

## Blockers/questions
- None.

## Last verification
- `node --test scripts/gate-runner.test.mjs scripts/gates.test.mjs scripts/check-commit-messages.test.mjs`: 27/27 pass.
- `pnpm gates` (pc-worker-ubuntu, load 13-35): all 59 passed; warm 99 s -> 87 s, cold target + warm sccache 289 s -> 278 s.
