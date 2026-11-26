# l4-20-render-rev

## Goal
Gitea #20: the render renders the branch head the long-render policy measured (`where.minutesOver`), never the head read again.

## Status
- Implemented, tested, specs amended; Opus review (6 items) fixed; ready to merge into sp4c-edit-breadth (not merged here; #20 stays open until merged).

## Next step
- Merge into sp4c-edit-breadth; close #20 citing the merge commit.

## Blockers/questions
- none

## Last verification
- `pnpm typecheck` (apps/finisherd): clean.
- vitest (fin-node addon built): agent-rules-args, agent-rules, media-render-rpc, chain, chain-seen, policy-gate, hooks-chain: 167/167 pass.
- gates: check-file-size, check-commit-messages, check-strip-types, check-module-escapes, check-error-ledger, check-principal-kind: ok.
