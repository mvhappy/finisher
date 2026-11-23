# win-followups

## Goal
#206 (Windows-only directory-change rescan in the library watcher) and #205's engine.test
event-loop case (strict only under FIN_STRICT_TIMING). The #188 escape suite landed separately.

## Status
- Integration merged; the branch's diff is watch.ts/watch.test.ts (#206) and engine.test.ts (#205).
- #206 review fix: a change names a directory only while the catalog holds it live (eventTarget).

## Next step
- Re-review; Linux watch.test + engine.test; land; close #206; comment #205 (other bullets open).

## Blockers/questions
- None.

## Last verification
- Windows 11 (497230c10): watch.test 7 passed, 2 skipped; the routing test fails without the fix.
- Windows 11 (13af43195): fin-node engine.test passed; credentials revoke_closes_live_connections
  20/20 (#207, commented).
