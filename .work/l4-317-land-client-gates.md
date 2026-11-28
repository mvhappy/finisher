# l4-317-land-client-gates

Goal: the merge queue (scripts/land-check.sh) runs the client gates as preview.yml's client-gates job (#317).
Stacked on home/l4-land-blame + home/l4-unred-849-skew (queued ahead; avoids land-check.sh conflicts).

## Status
- land-plan.mjs: `clientGates` selector; steps "client-gates build", "client gates" (alone, no rerun).
- land-check.sh: setup step "client-gates tools" when the plan has "client gates" (exit 2 = machine lacks a tool).
- scripts/land-client-gates.mjs (tools/build/run) + tests. Opus review findings fixed (933a5b9fa).
- Real run so far: the tools setup only (cold 29s, warm 1s). CI proxy timings: run 3m06s, skew-client 2m47s, skew-next 23m34s (4 cores, cold).

## Next step
- One real run of build + run (needs ~30 GB of builds above the 25 GB floor: no Linux worker has it now).
- Then land submit --lane l4 --remote home (no --task), land wait.

## Blockers/questions
- Disk: both Linux workers below/near the floor with other lanes' target dirs; the queue host is low on RAM.

## Last verification
- node --test scripts/land-*.test.mjs: 111 pass; pnpm gates: 59/59 at 933a5b9fa.
