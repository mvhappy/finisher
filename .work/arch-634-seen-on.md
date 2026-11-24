# arch-634-seen-on

## Goal
Seen-rev read cursors judged end to end in the server (#634 items 1–5, 7–11, the `branch.seen`
scan cap). Branch 2 (`arch-350-approval-exact`, plan Task 6) stacks on this one.

## Status
- Built; review minors and the re-check fixes done; own-records rule built (rewind-capped).
- Lands after Task 7a (fin reads move the cursor); order 7, #634, 6, 8. Do not merge before.

## Next step
- Review of the own-records rule; land after Task 7.

## Blockers/questions
- Overlaps (owner said proceed, disjoint lines only): `handlers.ts` and contracts
  `index.test.ts` with `sp7g-d11-gc`; sub-project 7 spec with `wip/sp7e2-am0`; plugins-first-class
  spec and generated core-types with `arch-316-presets-copied` (core-types also `md1-238`, `md1-285`).
- A person's own `tx.commit` with `tx.seenRev` still needs a payload `seenGeneration` (Task 8);
  until then the store refuses it `INVALID_OP`.
- Arch spec §6.3 "Not built" note left (file changed by three open branches).

## Last verification
- Re-check fixes: fin-store seen_rev 28 (2 new, red before the fix); fin-node 23 binaries ok;
  clippy -D warnings clean (fin-store, fin-node); vitest read-cursors, agent-session-seen,
  plugins-commands-seen, chain-seen 45 passed; typecheck clean.
