# p5-8j-t1-crash-loop

Goal: 8J Task 1, crash loops counted and blocking per project (plan `2026-11-28-sub-project-8j-agent-content.md` on `p5-plan-8j`, Decisions 1-3).

Status: implemented and tested in finisherd; the Rust error rows gained `projectId`/`libraryId`, but the generated catalogue is not regenerated yet.

Next step:
- `pnpm regen` (error catalogue: `packages/contracts/errors.json`, `src/generated/errors.ts`; command registry for `fin plugin enable --project`), commit the output.
- Then run `plugins-hooks.test.ts` with strict errors (the two crash-loop tests need the regenerated `HOOK_BLOCKED.projectId`).
- `cargo clippy -p fin -p fin-errors --all-targets -- -D warnings`; `FIN_REQUIRE_SERVER=1 cargo test -p fin --test plugin_enable_project`.
- `pnpm e2e` scenario `plugin-code` (step 7 changed), `node scripts/gates.mjs`.

Blockers/questions:
- Open point (plan): show project loops in `plugin.list` as `problems: [{code, projectId}]`; not built (left to the reviewer/controller).

Last verification: vitest `plugins-crash-loop-project`, `plugins-runtime-lifecycle`, `plugins-host-family`, `plugins-lifecycle`, `plugins-dev`, `plugins-command-names`, `hooks-engine`, `console-plugin`, contracts `audit` pass; `plugins-hooks` passes with `FIN_STRICT_ERRORS=0` only.
