# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check; the allow-list ends
with only the rpc-scoped sessionId/child of stored agent records.

## Status
- Done: every item and key rename; allow-list = rpc sessionId/child only; stale or unscoped
  entries fail the check; arch spec D39 note (§9 rule 12) and agent spec §11.2; RPC fixtures
  recaptured; console reads the wire names.
- Ready for review and merge into sp4c-edit-breadth (not merged).

## Next step
- Review; merge; close #571 citing the merge commit.

## Blockers/questions
- Inputs keep their old forms (library.add|set kinds "all", poll "demand"|n): decide whether
  they should also take the list/tagged forms.
- Streams (library.watch, review.watch) still mix `library`/`item` types: not checked.
- agent-console "--kind raises another kind" tests fail here (session interrupted before the
  budget card opens; runtime-engine stop(), not this branch): confirm on base, file if so.
- library/stages "pumping" fail with ASSET_UNREADABLE EACCES and fin-store scan
  non_utf8_names_are_foreign fails on /dev/shm here: environment, confirm on base.

## Last verification
- cargo test -p fin (FIN_REQUIRE_SERVER=1), every test binary and --bin fin: pass.
- clippy fin, fin-store, fin-plugin-api, fin-core -D warnings: clean; pnpm regen: fixpoint.
- gates: 54/55 (exports-pin typecheck, #696).
