# md1-388-matte-cleanup
Goal: #388, the matte failed-commit cleanup never unlinks a file a record may name.
Status: tests and fix committed; tsc clean; vitest not yet run (build host overloaded).
Next step: run media-matte.test.ts (red on the test commit, green on the fix), Codex review, land.
Blockers/questions: #363's orphan sweep waits on the owner (delete at open / command / never).
Last verification: cd apps/finisherd && pnpm exec tsc -p tsconfig.json (clean).
