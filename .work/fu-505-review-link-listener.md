# fu-505-review-link-listener

Goal: #505, the slow-listener case proves the reply does not wait for a branchReady listener, with no wall-clock bound.

Status: fix committed: the listener blocks the server's event loop until `fin` has exited (a marker file the shell writes after it); it can only see that exit if the reply was written before it ran.

Next step: review and land into sp4c-edit-breadth; close #505 citing the merge.

Blockers/questions: none.

Last verification: agent-review-link 20/20, 5 more runs under 8 CPU burners 20/20; with review-link.ts's setImmediate removed (listener before the reply) the case fails ("expected undefined to be '0'"); finisherd tsc clean.
