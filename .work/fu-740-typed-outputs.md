# fu-740-typed-outputs

## Goal
Gitea #740 (output typing) with #771 (the second sanctioned pre-release pass: the media results'
clashing keys renamed at the wire), and the #740 review's findings (B1-B3, S1-S4, O1, O2, O4).

## Status
- Review fixes in: the root check, stored-marker places, the RPC answers typed (B2), the render
  report renamed (B1), `kept` pass-throughs with byte tests (S2), the contracts config (S3).

## Next step
- The pins are decided (coordinator, 2026-11-25); land the branch into sp4c-edit-breadth, then close #740 and #771 citing the merge.

## Blockers/questions
- Owner: rename the seven pinned answers' clashing keys (a third breaking pass) or keep them pinned.

## Last verification
- 2026-11-26: `node --test scripts/output-conventions.test.mjs scripts/check-registry.test.mjs`
  44/44; registry gate (base sp4c-edit-breadth) ok; `pnpm regen` no diff; contracts vitest
  224/224 (root and package); `node scripts/gates.mjs` 57/57; clippy `-p fin` clean; tsc clean.
- Base #777 (ENGINE_BUSY sweepMattes at open) fails the server tests and e2e; with the sweep
  skipped locally (not committed): `cargo test -p fin` all pass, finisherd media/diagnostics/
  fonts/plugins/presence files pass, e2e render look listen pass, RPC fixtures run values only.
