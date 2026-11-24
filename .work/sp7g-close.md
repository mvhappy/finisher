# sp7g-close

Goal: close 7G: Task 15 (e2e `workspace` scenario), then Task 16 (spec as built), Task 17 (cross-platform).

Status: Task 15 done and committed (`scripts/e2e/workspace.mjs`, `workspace-lib.mjs`, `workspace.test.mjs`, registered in `scripts/e2e.mjs`); the plan's Task 15 *As built* note is written, nothing ticked.

Next step: Task 16 (spec as built, cross-references, tracker).

Blockers/questions:
- Task 5 (paper edits) is not built (8C `compose::paper_edit` not on integration): scenario step 11 is skipped with a reason; re-check at Close.
- Step 8's drawing (`fin look`, a waited render) was never run: the build host has no GPU adapter; run once on a host with one (`FIN_REQUIRE_GPU=1 pnpm e2e workspace`).

Last verification: `pnpm e2e workspace` twice PASS (no adapter), `node --test scripts/e2e/workspace.test.mjs` PASS, gates see the commit.
