# md1-388-matte-cleanup
Goal: #388, the matte failed-commit cleanup never unlinks a file a record may name.
Status: reworked after two Codex reviews: a failed commit removes no file (left to the #363 sweep); tsc and vitest pending on worker1.
Next step: worker1 verify (red at 3b8816f0d, green at head), Codex re-check, land.
Blockers/questions: #363's orphan sweep waits on the owner (delete at open / command / never).
Last verification: cd apps/finisherd && pnpm exec tsc -p tsconfig.json (clean).
