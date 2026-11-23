# arch-242-person-present

Goal: Task 5a of docs/superpowers/plans/2026-11-23-arch-subject.md (#242, arch D53): `personPresent(p, origin)` in principal.ts, used by chain/authorize.ts and the plugin planner (plans.ts, rpc.ts `Asker.present`, lifecycle.ts).

Status: Codex review fixes in (start sweep discards every stored plan; `Asker.present` lazy; chained console refresh test); re-check pending. Not merged.

Next step: re-check of the review fixes; 5b (`diagnostics.export`, handlers.ts) rides Task 4's branch in Batch B; #242 closes after 5b.

Blockers/questions:
- The chain now hands handlers its memoized origin (`ChainOptions.origin`, chain.ts): a file outside 5a's list, needed because handlers.ts (at its cap) builds the plugin RPCs.
- `autoUpdate` (a person's refresh) now asks `present` too; `seesPaths` and `registryRefresh(id, by.human)` still read `human` (disclosure, not a person check): owner to confirm.

Last verification: review fixes: vitest lifecycle+chain+registries+review+runtime-lifecycle+console-plugin 141/141 (new tests red on the base for findings 1, 2); finisherd typecheck clean; gates 50/50.
