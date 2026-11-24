# xcut-230-handlers-move

## Goal
Registries plan Task 6 Step 5 (#230) for auth, server, history, media, diagnostics: move their
inline handlers out of `inlineHandlers` (`apps/finisherd/src/handlers.ts`) into feature modules
exporting `rpcHandlers(ctx)`. Not `project` (tx.commit stays inline), not Step 6+; the pin stays.

## Status
- auth: done (`auth/rpc.ts`).
- server, history, media, diagnostics: open.

## Next step
- Move `server.*` into `server-rpc.ts` (RPC_TAGS/CAPABILITIES move with it, re-exported by handlers.ts).

## Blockers/questions
- none

## Last verification
- auth: typecheck, regen, handlers.test.mjs, check-registries, pin/assembly/chain/protocol and auth suites pass.
