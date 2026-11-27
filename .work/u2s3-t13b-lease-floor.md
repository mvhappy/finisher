# u2s3-t13b-lease-floor

Goal: U2 stage 3 Task 13b (the lease_branches floor across restarts), per docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md.
Status: review round 1 fixed (B1 restart re-takes raised; B2 run refused on a failed raise; optional: tick test, 250 ms raise wait, crash case noted).
Next step: full verification (fin-store test-hooks suite, fin-node, clippy both ways, pnpm gates), then report.
Blockers/questions: none.
Last verification: lease_floor 13/13; mutations: note_floors removed -> B1 test fails; Cannot disabled -> both B2 tests fail; 5 s raise wait -> busy test fails.
