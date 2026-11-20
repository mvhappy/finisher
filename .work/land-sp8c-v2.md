# land-sp8c-v2: land 8C Tasks 7, 10, 13 (sp8c-v2) on sp4c-edit-breadth

## Goal
- Land sp8c-v2 (8C Tasks 7, 10, 13, reviewed with fixes) on integration.

## Status
- Integration merged again 2026-11-20 twice: contracts `index.test.ts` stream set; then 7G Batch A: `fin` output codes (agent + analysis tables), console.test.ts exit-code test (set compare incl. analysis), scopes.ts imports. Both sides kept.

## Next step
- Full set 2026-11-20 green but hooks-chain budget (handlers.ts 600>595) → refactor commit; Codex review of it, then land; delete sp8c-v2, sp8c-t7, sp8c-t7-v2, sp8c-t10, sp8c-t13, sp8c-t13-fix, sp8c-t13-v2, sp8c-t15a.

## Blockers/questions
- None.

## Last verification
- 2026-11-20 (before the refactor): cargo test 5563/0, clippy clean, gates 42/42, e2e rc 0, vitest 5713 passed, 1 failed (hooks-chain budget); after: hooks-chain, analysis-models, console tests 61/61, typecheck ok.
