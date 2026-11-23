# arch-325-alias-resolution

Goal: D54 Task 2 (#325): persisted references (rules, remembered approvals, role rules, hook matches, skills, eval task lines, attribution, the journal) resolve through command aliases (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Task 2). Stacked on `arch-325-command-ids` (Task 1, under review).

## Status
- Done: `resolveCommand`/`namesOf`/`idOf`; `commandNaming` candidates; rules, remembered lifts, `RULE_DENIED.matchedAs`; `renamed`/`oldNamesOnly` in rule and hook listings; `FinIndex` and attribution read aliases; journal names the id; bundled roles, skills and eval tasks pinned to current names; spec; plan findings; plugin-alias issue #550.
- Awaiting coordinator review; merge after Task 1.

## Next step
- Coordinator: review; merge Task 1 first, then this branch. This file is deleted by the merge commit.

## Blockers/questions
- `loadTasks` does not resolve eval names at load (would add a `@finisher/contracts` dependency to `packages/eval`); bundled tasks are checked by `guide_topics_tests.rs` instead. Owner: is that enough?
- The `sp7g-f21-plan-reach` plugin-command path is not tested here (branch not merged).
- Link #550 from the `arch-186-plugin-command-identity` thread (done on #325 only).

## Last verification (2026-11-23)
- vitest: contracts + agent-command-of, agent-rules, agent-remember-lift, agent-roles, hooks-engine, hooks-config, agent-attribution (266) and 12 neighbouring suites (237), FIN_REQUIRE_SERVER=1: pass. tsc (finisherd, contracts): clean.
- `cargo test -p fin guide_topics` (4), `cargo clippy -p fin --all-targets -D warnings`, `cargo fmt --check`: pass.
- gates.mjs node steps: pass but check-clippy-config (pre-existing, #549). Cargo steps (clippy all, wasm) not run: under 25 GB free.
