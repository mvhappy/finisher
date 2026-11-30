# fu-1029-escapee-flake

Goal: make the agent-scope-marker `escapee()` helper escape its group deterministically (#1029).
Status: fix committed (test only) and verified; in the land queue.
Next step: land; close #1029 citing the merge commit.
Blockers/questions: none.
Last verification: 300 ms delayed-setsid repro: old helper 3/3 fail, new 3/3 pass; file 10/10 with FIN_STRICT_TIMING=1; finisherd typecheck clean (loaded Linux host, under heavy).
