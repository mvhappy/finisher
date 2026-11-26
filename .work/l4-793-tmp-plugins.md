# l4-793-tmp-plugins

## Goal
Gitea #793 (owner decision 2026-11-26): the CLI-home guard leaves Codex's `~/.codex/.tmp/plugins/` to path protection (a nested `CODEX_SUBFOLDERS` entry) and keeps identity-walking the rest of `.tmp/`.

## Status
- Implemented with tests; Opus review fixed (spec merge conflict, file at a clone's folder, `.git` lookup by the real entry, tests, wording). Not merged; #793 stays open until merged.

## Next step
- Review, then merge into sp4c-edit-breadth; close #793 citing the merge commit.

## Blockers/questions
- none

## Last verification
- vitest apps/finisherd/test/agent-cli-*.test.ts + agent-workspace-capture.test.ts: 31 files, 1578 passed, 5 skipped.
- Pre-review inventory: 6 of the review tests fail (file at `plugins`/`.tmp/plugins`, darwin/win32 nested folding).
- tsc -p apps/finisherd/tsconfig.json, check-file-size, check-module-escapes, check-commit-messages: ok.
