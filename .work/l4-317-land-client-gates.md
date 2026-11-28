# l4-317-land-client-gates

Goal: the merge queue (scripts/land-check.sh) runs the client gates as preview.yml's client-gates job (#317).
Stacked on home/l4-land-blame + home/l4-unred-849-skew (queued ahead; avoids land-check.sh conflicts).

## Status
- land-plan.mjs: `clientGates` selector (CLIENT_GATE_CRATES/PACKAGES/FILES), steps "client-gates build", "client gates" (group tests, no rerun).
- land-check.sh: setup step "client-gates tools" when the plan has "client gates" (exit 2 = machine lacks a tool).
- scripts/land-client-gates.mjs (tools/build/run) + land-client-gates.test.mjs; land-plan tests updated.

## Next step
- Real run of the steps (worker1 is below the 25 GB disk floor: run on worker2), measure time, decide the group.
- Fresh Opus review of the diff; fix; land submit --lane l4 --remote home (no --task).

## Blockers/questions
- none

## Last verification
- node --test scripts/land-*.test.mjs: 105 pass (+9 in land-client-gates.test.mjs).
