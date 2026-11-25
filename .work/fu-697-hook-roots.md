# fu-697-hook-roots

Goal: #697: the project, library and linked folders are known roots for plugin hook payloads, pinned snapshots (host calls, command runs) and the plugin log scrub.
Status: built; targeted tests, tsc and gates run (see Last verification). Not merged.
Next step: review, then merge into sp4c-edit-breadth; close #697 citing the merge commit.
Blockers/questions: none.
Last verification: 2026-11-25 review fixes: vitest plugins-hooks, -calls, -log-scrub, -errors, projects, plugin command files: all pass (2 skipped); finisherd tsc ok; pnpm gates 57/57.
