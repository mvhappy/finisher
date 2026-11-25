# fu-471-server-two-dirs

Goal: #471, "servers on two server-data dirs run side by side" fits its budget under load and never leaves a server writing into a removed dir.

Status: fix committed: the two servers start together (no shared lock, port or step serialises them: two concurrent starts take as long as one); the teardown waits for every start the test made and stops it before removing the dirs.

Next step: review and land into sp4c-edit-breadth; close #471 citing the merge.

Blockers/questions: none.

Last verification: with each finisherd start delayed 16 s (an injected --import), before: timed out at 30 s; after: passes in 23 s; with 35 s, the timeout is a hang guard and the teardown still stops both servers (no ENOTEMPTY, no process left); server.test 17/17, 3 more runs under 20 CPU burners 17/17; finisherd tsc clean.
