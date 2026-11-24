# sp7g-close

Goal: close 7G: Task 15 (e2e `workspace` scenario), Task 16 (spec as built), Task 17 (cross-platform).

Status: Tasks 15 and 16 written, reviewed, ticked in the plan; spec 7 revision 15, arch, sp8 and plan notes done.

Next step: Task 17 (controller-run; needs the macOS and Windows hosts); then merge.

Blockers/questions:
- Task 5 (paper edits) not built: 8C `compose::paper_edit` (Task 19) is not on integration; e2e step 11 skips with that reason; re-check at merge. #684.
- Committed placements are never collected (Decision 13); #685.
- Step 8's drawing (`fin look`, a waited render) never ran: no GPU adapter on the build host (#680): `FIN_REQUIRE_GPU=1 pnpm e2e workspace`.
- Owed to Task 17: Windows `gc_reparse_point_not_followed` (#668); macOS/Windows/Linux full runs.
- Task 15's full `pnpm e2e` (all scenarios) not run; only `pnpm e2e workspace`.

Last verification: `pnpm e2e workspace` twice PASS (no adapter), `node --test scripts/e2e/workspace.test.mjs` PASS; `node scripts/gates.mjs` on the docs commit (see its message).
