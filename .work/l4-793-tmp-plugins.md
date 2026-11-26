# l4-793-tmp-plugins

## Goal
Gitea #793 (owner decision 2026-11-26): the CLI-home guard leaves Codex's `~/.codex/.tmp/plugins/` to path protection (a nested `CODEX_SUBFOLDERS` entry) and keeps identity-walking the rest of `.tmp/`.

## Status
- Implemented with tests (nested `Subfolder.sub` → `ScanDir.nested`; inventory, `growsListed`, `merged`, nested clones' `.git`); spec 7 §7.4 amended. Not merged; #793 stays open until merged.

## Next step
- Review, then merge into sp4c-edit-breadth; close #793 citing the merge commit.

## Blockers/questions
- Push to Gitea pending if the DNS outage persists.

## Last verification
- vitest apps/finisherd/test/agent-cli-*.test.ts + agent-workspace-capture.test.ts: 30 files, 1556 passed, 5 skipped.
- Old code: 6 of the new tests fail (agent-cli-codex-tmp-plugins.test.ts).
- tsc -p apps/finisherd/tsconfig.json, check-file-size, check-module-escapes: ok.
