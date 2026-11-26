# l4-20-render-rev

## Goal
Gitea #20: the render renders the branch head the long-render policy measured (`where.minutesOver`), never the head read again.

## Status
- Design: `renderMinutes` returns `{minutes, read}`; command rules return `allow {read}` for a call let through; `runPolicies` keeps it; the chain passes `ChainOptions.read`; `media.render` renders that snapshot.
- Specs amended (arch item 26, sub-project 7 §7.2). Tests added in agent-rules-args and media-render-rpc.

## Next step
- Run the touched vitest files and tsc; fix failures; push.

## Blockers/questions
- none

## Last verification
- `pnpm typecheck` (apps/finisherd): clean.
