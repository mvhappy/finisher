# arch-242-person-present

Goal: Task 5a of docs/superpowers/plans/2026-11-23-arch-subject.md (#242, arch D53): `personPresent(p, origin)` in principal.ts, used by chain/authorize.ts and the plugin planner (plans.ts, rpc.ts `Asker.present`, lifecycle.ts).

Status: implemented, tests green (plugins-lifecycle "a person present"); awaiting the coordinator's Batch A review. Not merged.

Next step: Codex review of Batch A (Tasks 1, 2, 3, 5a); 5b (`diagnostics.export`, handlers.ts) rides Task 4's branch in Batch B; #242 closes after 5b.

Blockers/questions:
- The chain now hands handlers its memoized origin (`ChainOptions.origin`, chain.ts): a file outside 5a's list, needed because handlers.ts (at its cap) builds the plugin RPCs.
- `autoUpdate` (a person's refresh) now asks `present` too; `seesPaths` and `registryRefresh(id, by.human)` still read `human` (disclosure, not a person check): owner to confirm.

Last verification: vitest lifecycle+chain+8 plugin suites 194/195 (hooks-chain: `fin` binary absent, ENOENT, unrelated); finisherd typecheck clean; gates 50/50.
