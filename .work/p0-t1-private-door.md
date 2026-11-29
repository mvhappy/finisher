# p0-t1-private-door (P0 Task 1, #967)

Goal: fc §2.4 gate 3 for TypeScript host code: provenance.ts, check-private-door.mjs, allow-list.

Status: three commits done (spec §2.3 rows, provenance migration, gate); 25 gate tests pass, real tree passes.

Next step: full verification (fin-node build, finisherd vitest + tsc, pnpm gates) on a machine with RAM; then land submit.

Blockers/questions:
- If #879 (p5-8j-t5-critic) lands first: in the merge, BUNDLED_DEFAULT_ROLE becomes defaultRole() in plugins/bundled-packs.ts (callers agent/rpc.ts, session-environment.ts, planner.ts) and bundled-packs.ts gets a debt entry closing P0 Task 11.

Last verification: node --test scripts/check-private-door.test.mjs 25/25; node scripts/check-private-door.mjs clean; finisherd tsc clean before the gate commit.
