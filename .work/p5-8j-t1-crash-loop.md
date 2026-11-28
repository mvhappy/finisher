# p5-8j-t1-crash-loop

Goal: 8J Task 1, crash loops counted and blocking per project (plan `2026-11-28-sub-project-8j-agent-content.md` on `p5-plan-8j`, Decisions 1-3).

Status: implemented, error catalogue regenerated, all listed checks pass on Linux; ready for review.

Next step:
- Review and land.

Blockers/questions:
- Open point (plan): show project loops in `plugin.list` as `problems: [{code, projectId}]`; not built (left to the reviewer/controller).

Last verification (2026-11-28, Linux): `pnpm regen` clean after commit; `cargo clippy -p fin -p fin-errors --all-targets -- -D warnings` ok; `cargo test -p fin-errors` ok; `FIN_REQUIRE_SERVER=1 cargo test -p fin --test plugin_enable_project` 1/1; vitest (root config, strict errors) `plugins-crash-loop-project`, `plugins-hooks`, `plugins-runtime-lifecycle`, `plugins-lifecycle`, `hooks-engine`, `console-plugin` 168/168; `node scripts/gates.mjs` 59/59; `pnpm e2e -- plugin-code` ok.
