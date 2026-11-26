# l4-793-card-wait

## Goal
Fix the cause of #793: agent-claude-auto `harness_policy_on_for_claude_code` timing out waiting for the card under load.

## Status
- Cause: the suite ran on the runner's real HOME; unconfined, the CLI-home guard lists `~/.claude` and `~/.codex` for credential identities on every file-tool decision, so the Read's guard job walked the runner's Codex `.tmp/` (2,416 folders, 10,431 entries): 0.2 s idle, up to 0.65 s at load ~32/12 cores; once past the path worker's 1 s run bound it was denied `decisionLate`, no card, 20 s `until` timeout.
- Fix: the file gives each test its own empty HOME (as `codex-session.ts` `ownHome`); `openCard`'s timeout names the decisions made instead.

## Next step
Review and merge into sp4c-edit-breadth; close #793 citing the merge commit.

## Blockers/questions
- Owner: product cost stays — every unconfined file-tool decision re-walks the user's `~/.codex/.tmp/` (classified "walked whole", `cli-secrets.ts` `CODEX_SUBFOLDERS`); a large one can push real decisions past the 1 s bound.

## Last verification
- Alone: 26/26. Under 24 busy loops on 12 cores, 5 runs x 8 parallel copies of the file: 1,040/1,040; guard job max 25 ms (was 646 ms).
