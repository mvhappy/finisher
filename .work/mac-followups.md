# mac-followups

Goal: macOS follow-up issues (#232, #103, #67, #32, #171 recording, #235 free rows) on the Mac.

Status:
- #232 fixed (test asserts one folder on case-insensitive APFS).
- #32 fixed in the test's waiting only (settle outlasts FSEvents' report of the start).
- #261 fixed (follow-up): the Linux case-sensitivity path-rule test runs over virtualFs.
- #103, #67: no change needed; evidence in their comments.
- #171 (macOS facts) and #235 (free rows) recorded as comments.

Next step: coordinator review, Linux run, merge; then close #232, #32, #261, #67, #103.
- #23 Metal run: 11 failures, test-only fix in #266 (files held by sp6b2-c).

Blockers/questions: none on this branch (owner items are on #235 and #189).

Last verification (the Mac, 2026-11-19; merged integration 27ed9895): vitest media-render-preflight, library/watch,
agent-path-rules, storage, fin-node engine, agent-sandbox (FIN_REQUIRE_SANDBOX=1) pass;
typecheck gate clean.
