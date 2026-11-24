# xcut-230-handlers-move

## Goal
Registries plan Task 6 Step 5 (#230) for auth, server, history, media, diagnostics: move their
inline handlers out of `inlineHandlers` (`apps/finisherd/src/handlers.ts`) into feature modules
exporting `rpcHandlers(ctx)`. Not `project` (tx.commit stays inline), not Step 6+; the pin stays.

## Status
- auth, server, history, media, diagnostics: moved (`auth/rpc.ts`, `server-rpc.ts`, `history-rpc.ts`, `media/rpc.ts`, `diagnostics-rpc.ts`).
- Inline still: the `project` feature and `history.drop` (contracts `rpc/review.ts`).

## Next step
- Review and merge into sp4c-edit-breadth; then the `project` move and Step 6 (delete the pin).

## Blockers/questions
- none

## Last verification
- diagnostics: typecheck, regen, pin/assembly/chain/protocol/diagnostics* pass.
