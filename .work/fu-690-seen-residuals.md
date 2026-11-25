# fu-690-seen-residuals

Goal: #690's remaining items: history dry-run cursor check, main.ts headroom, a person's blind snap.rev test.

Status: all three done and verified; ready for review and merge into sp4c-edit-breadth.

Next step: review, then merge into sp4c-edit-breadth (owner).

Blockers/questions:
- #690 stays open for two comments: the person cursor shared across $FIN_AUTHOR (design choice) and the rewind race between fin's snapshot and the host's pin (needs a seenGeneration in plugin.command.run).

Last verification: cli_history 25/25 (FIN_REQUIRE_SERVER=1); plugins-commands-seen vitest 12/12; finisherd typecheck; gates 56/56.
