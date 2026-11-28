# p5-8j-t1-crash-loop

Goal: 8J Task 1, crash loops counted and blocking per project (plan `2026-11-28-sub-project-8j-agent-content.md` on `p5-plan-8j`, Decisions 1-3); review fixes of #871.

Status: review fixes implemented (projectId id schema and refusals, one loop per library, `problems` in plugin.list/info, scope-record pruning, minReaderVersion 9, tests).

Next step:
- Run the six finisherd test files, `node scripts/gates.mjs`, `pnpm e2e -- plugin-code`; then delete this file in the final commit.

Blockers/questions:
- Host disk hovers under 25 GB (other lanes' builds).

Last verification (2026-11-28, Linux): `pnpm regen` ok; clippy `-p fin -p fin-errors` ok; `cargo test -p fin --test plugin_enable_project` 1/1; `cargo test -p fin --bin fin plugin::out` 4/4; `plugins-crash-loop-project` 28 tests (3 fixed after the first run, re-run pending in the full set).
