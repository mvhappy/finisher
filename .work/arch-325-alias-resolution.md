# arch-325-alias-resolution

Goal: D54 Task 2 (#325): persisted references (rules, remembered approvals, role rules, hook matches, skills, eval task lines, attribution, the journal) resolve through command aliases (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Task 2). Stacked on `arch-325-command-ids` (Task 1).

## Status
- Done: Task 2 as built; `arch-325-command-ids` (38c1993a3) merged in (agent spec §11.2: Task 1's "next major release" and exit-code wording, then Task 2's persisted-references bullet); review nits O1 (plan review-fixes line), O2 (§9.3 hook payload `commands`), O3 (`RuleSet.lifts` comment); `sp4c-edit-breadth` merged in.
- Awaiting coordinator review; merge after Task 1.

## Next step
- Coordinator: review; merge Task 1 first, then this branch. This file is deleted by the merge commit.

## Blockers/questions
- `loadTasks` does not resolve eval names at load (would add a `@finisher/contracts` dependency to `packages/eval`); bundled tasks are checked by `guide_topics_tests.rs` instead. Owner: is that enough?
- The `sp7g-f21-plan-reach` plugin-command path is not tested here (branch not merged). The plan's "Running streams" line still says it is in Task 2's tests (planned, not built).
- Link #550 from the `arch-186-plugin-command-identity` thread (done on #325 only).

## Last verification (2026-11-23, after the sp4c-edit-breadth merge)
- vitest: contracts (110) and agent-command-of, agent-rules, agent-remember-lift, agent-roles, hooks-engine, agent-attribution, hooks-config (160), FIN_TEST_HOOKS=1 FIN_REQUIRE_SERVER=1 with the test-hooks fin-node (FIN_NODE_BINARY_DIR): pass. tsc (finisherd, contracts): clean.
- `cargo test -p fin guide_topics` (4), `cargo clippy -p fin --all-targets -D warnings`: pass.
- `node --test scripts/check-registry.test.mjs` (7), `node scripts/check-registry.mjs`: pass. `node scripts/gates.mjs`: all 52 passed.
