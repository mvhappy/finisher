# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done and committed; spec 7 §4.5, §4.6, §25.4 amended.

Next step: merge origin/sp4c-edit-breadth, push, full land-check (LAND_CHECK_SERIAL=1); report to lane c.

Blockers/questions: none.

Last verification: 12 targeted vitest files 193 passed / 2 skipped (pinned-binary tests, no .cache/codex); 8 codex-backed suites 176 passed; finisherd typecheck clean; gates 62/62; trust check verified on this Mac (/opt/homebrew/bin, /usr/local/bin, real ACL grants).
