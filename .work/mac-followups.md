# mac-followups

Goal: macOS follow-up issues (#232, #103, #67, #32, #171 recording, #235 free rows) on the Mac.

Status:
- #232 fixed (test asserts one folder on case-insensitive APFS).
- #32 fixed in the test's waiting only (settle outlasts FSEvents' report of the start).
- #103 no change: agent profile enforced on macOS; launcher test runs its after-close check.
- #67 no change: causes fixed by d15573e7 (auto backup off the long-call path) and b876ef93.

Next step: #189 on branch mac-hook-ready; #171 recording; #235 free rows.

Blockers/questions: none.

Last verification: vitest media-render-preflight, library/watch, storage, fin-node engine,
agent-sandbox (FIN_REQUIRE_SANDBOX=1) pass on the Mac.
