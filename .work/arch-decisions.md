# arch-decisions

## Goal
Record the owner's architecture decisions of 2026-11-19 (arch D38–D55) in the owning specs and file one Gitea issue per work item. Docs only, no code.

## Status
- Amendments written in all eight spec files (arch §2 rows D38–D55, §5 seam table; sub-project 4, 5, 6, 7, 8; plugins-first-class; mobile note).

## Next step
- Independent consistency review of the diff against the decisions; fix findings.
- File the Gitea issues, each pointing at its spec section.

## Blockers/questions
- Owner review of the branch before it merges into the integration branch.

## Last verification
- `node scripts/check-file-size.mjs` passes. Full gates not run (docs-only change).
