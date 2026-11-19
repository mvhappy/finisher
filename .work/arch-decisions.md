# arch-decisions

## Goal
Record the owner's architecture decisions of 2026-11-19 (arch D38–D55) in the owning specs and file one Gitea issue per work item. Docs only, no code.

## Status
- Amendments written in the eight spec files and corrected after an independent review; nothing else on this branch.
- Work items filed as Gitea issues #298–#328.

## Next step
- Owner reviews the branch; then merge it into the integration branch (the merge commit deletes this file).
- U2 stage 1 (#214) picks up #301 and the persisted parts of #314 before its model bump; U2 stages 2–3 (#215, #216) pick up #326; 7G picks up #303 and #325.

## Blockers/questions
- Owner review of the branch.

## Last verification
- `node scripts/check-file-size.mjs` and `node scripts/check-commit-messages.mjs` pass. Full gates not run (docs-only change).
