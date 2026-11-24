# xcut-230-handlers-move

## Goal
Registries plan Task 6 Step 5 (#230) for auth, server, history, media, diagnostics: move their
inline handlers out of `inlineHandlers` (`apps/finisherd/src/handlers.ts`) into feature modules
exporting `rpcHandlers(ctx)`. Not `project` (tx.commit stays inline), not Step 6+; the pin stays.

## Status
- auth: done (`auth/rpc.ts`).
- server: done (`server-rpc.ts`; RPC_TAGS/CAPABILITIES re-exported by handlers.ts).
- history: done (`history-rpc.ts`); `history.drop` stays inline (contracts `rpc/review.ts`).
- media: done (`media/rpc.ts`).
- diagnostics: open.

## Next step
- Move `diagnostics.*` into `diagnostics-rpc.ts`.

## Blockers/questions
- none

## Last verification
- media: typecheck, regen, pin/assembly/chain/protocol, media-*/asset-*/fonts/eval suites pass except #655 (macOS: media-look ×4, media-vetted ×1).
