# arch-322-journal

Goal: D51 Task 6 (#322): the journal's `agent.toolCall` v2 in the neutral shape; stored names outside the table are kept (plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Task 6).

Status: steps 6.1-6.4 done and the review's four suggestions fixed; 6.5 verified except what needs the third_party submodules. Not merged.

Next step: on a host with the submodules run `pnpm gates` in full and the server cases of `agent-journal-server` and `agent-tool-call` tests; then merge into integration.

Blockers/questions:
- `apps/finisherd/src/agent/journal.ts` also changed by `fu-l2-402` (open, disjoint lines): `git merge-tree` merges it cleanly.
- The plan's "Batch C review (Codex)" line is still open (a reviewer's step).

Last verification (after the review fixes): fin-core events tests, doctests, clippy, wasm32 build, fin-journal and fin-dataset-inputs tests, core-types generate (second run no diff), typecheck, the journal and agent unit tests (server-spawning cases need fin-workers); gates 52/54 (check-native-deps and the fin-workers clippy need the submodules).
