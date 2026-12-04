# fix-1110-moved-reopen

Goal: fix #1110, the flaky registry test "a moved project whose new folder is replaced while it reopens".

Status: test fixed; Lane A to review and submit to the land queue (not submitted).

Next step: Lane A review, land-check, then close #1110 citing the merge commit.

Blockers/questions: none. Windows not run here (expects the old engine's lease record at epoch 1, unreleased, as the sibling tests do).

Last verification (macOS): projects.test.ts 33/33; the test 20/20 in a row; passes with a 40 ms late subscriber and 3 s before the move injected; tsc --noEmit (apps/finisherd) clean.
