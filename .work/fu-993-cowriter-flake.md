# fu-993-cowriter-flake

Goal: fix #993: agent-cowriter "rollback per author" flaked (line 388) in loaded full finisherd runs.
Status: fix (test only: c1 waits until a2 landed) verified; in the land queue.
Next step: land; close #993 citing the merge commit.
Blockers/questions: none.
Last verification: repro (a2 held 1 s between snapshot and commit) fails before, passes after; file 10/10 with FIN_STRICT_TIMING=1; agent-cowriter passed in 10/10 full apps/finisherd runs on a loaded Linux host (other files' failures there are separate issues).
