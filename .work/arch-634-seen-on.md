# arch-634-seen-on

## Goal
Seen-rev read cursors judged end to end in the server (#634 items 1–5, 7–11, the `branch.seen`
scan cap). Branch 2 (`arch-350-approval-exact`, plan Task 6) stacks on this one.

## Status
- Merged with integration after Task 7a (2a699126f); ready to land (order: #634, Task 6, Task 8).

## Next step
- Land (owner). Then file this file's open items as issues.

## Blockers/questions
- Overlaps (owner said proceed, disjoint lines only): `handlers.ts` and contracts
  `index.test.ts` with `sp7g-d11-gc`; sub-project 7 spec with `wip/sp7e2-am0`; plugins-first-class
  spec and generated core-types with `arch-316-presets-copied` (core-types also `md1-238`, `md1-285`).
- A person's own `tx.commit` with `tx.seenRev` still needs a payload `seenGeneration` (Task 8);
  until then the store refuses it `INVALID_OP`.
- Arch spec §6.3 "Not built" note left (file changed by three open branches).

## Last verification
- On the merged tree: fin-store seen_rev 28; fin-node 23 binaries; fin (FIN_REQUIRE_SERVER=1)
  57 binaries, 782 tests, cli_seen 18, cli_view 11, cli_seen_live 2; vitest seen/plugin 104,
  30-file agent sweep 534/537 (agent-carve flakes; 20/20 alone); clippy clean (#649 only);
  typecheck clean; gates 55/55.
