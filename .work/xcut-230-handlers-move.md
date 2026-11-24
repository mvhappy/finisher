# xcut-230-handlers-move

## Goal
Registries plan Task 6 Step 5 (#230) for auth, server, history, media, diagnostics: move their
inline handlers out of `inlineHandlers` (`apps/finisherd/src/handlers.ts`) into feature modules
exporting `rpcHandlers(ctx)`. Not `project` (tx.commit stays inline), not Step 6+; the pin stays.

## Status
- auth: done (`auth/rpc.ts`).
- server: done (`server-rpc.ts`; RPC_TAGS/CAPABILITIES re-exported by handlers.ts).
- history: done (`history-rpc.ts`); `history.drop` stays inline (contracts `rpc/review.ts`).
- media, diagnostics: open.

## Next step
- Move the inline media/asset/eval/fonts tags into `media/rpc.ts`.

## Blockers/questions
- none

## Last verification
- history: typecheck, regen, pin/assembly/chain/protocol/history/history-drop/reviews-conflicts/tx-idem-branch pass.
