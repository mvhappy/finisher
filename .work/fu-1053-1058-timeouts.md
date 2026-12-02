# fu-1053-1058-timeouts

Goal: fix flaky #1053 (warm-review gate test) and #1058 (console stop test) at their cause.

Status: done; reported to L3. Not landed (L3 lands).

Next step: L3 reviews and lands; close #1053 and #1058 citing the merge commit.

Blockers/questions: none.

Last verification: 10 rounds x 4 parallel copies + 6 CPU burners under heavy, FIN_STRICT_TIMING=1 (5 s): 40/40 each; both files 48/48; pnpm gates all 65 passed.
