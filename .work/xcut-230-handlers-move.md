# xcut-230-handlers-move

## Goal
Registries plan Task 6 Step 5 (#230) for auth, server, history, media, diagnostics: move their
inline handlers out of `inlineHandlers` (`apps/finisherd/src/handlers.ts`) into feature modules
exporting `rpcHandlers(ctx)`. Not `project` (tx.commit stays inline), not Step 6+; the pin stays.

## Status
- auth: done (`auth/rpc.ts`).
- server: done (`server-rpc.ts`; RPC_TAGS/CAPABILITIES re-exported by handlers.ts).
- history, media, diagnostics: open.

## Next step
- Move `branch.*`/`history.*` (contracts `rpc/history.ts`) into `history-rpc.ts`.

## Blockers/questions
- none

## Last verification
- server: typecheck, regen, pin/assembly/chain/protocol/server/tx-dry-run pass.
