# arch-634-seen-on

## Goal
Seen-rev read cursors judged end to end in the server (#634 items 1–5, 7–11, the `branch.seen`
scan cap). Branch 2 (`arch-350-approval-exact`, plan Task 6) stacks on this one.

## Status
- Built; review minors fixed. B1 ruled: add the own-records rule (Task 4 point 8, `seenThrough`).
- Lands after Task 7 (fin reads move the cursor); order 7, #634, 6, 8. Do not merge before.

## Next step
- Own-records rule, test-first (store `seenThrough`, server moves the cursor); plan edits.

## Blockers/questions
- Overlaps (owner said proceed, disjoint lines only): `handlers.ts` and contracts
  `index.test.ts` with `sp7g-d11-gc`; sub-project 7 spec with `wip/sp7e2-am0`; plugins-first-class
  spec and generated core-types with `arch-316-presets-copied` (core-types also `md1-238`, `md1-285`).
- A person's own `tx.commit` with `tx.seenRev` still needs a payload `seenGeneration` (Task 8);
  until then the store refuses it `INVALID_OP`.
- Arch spec §6.3 "Not built" note left (file changed by three open branches).

## Last verification
- vitest: seen/cursor/plugin/agent suites green; agent-carve flaky only under load;
  hook_fin_call (known). cargo test fin-store seen, fin-plugin-api protocol; clippy clean.
- gates: 2 of 55 fail, both known (#656 fin-workers tests, rust-fmt fixed since).
