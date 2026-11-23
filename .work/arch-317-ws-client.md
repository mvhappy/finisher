# arch-317-ws-client

Goal: plan 2026-11-23-arch-client-gates Task 1 (#317, arch D49): the browser's RPC client over the wire `fin` speaks.

## Status
- wire.ts, ws-client.ts, ClientRpc (rpc.ts), index exports, spec notes (media §12, control-plane §3.6): done.
- Review findings 1-7 fixed (INTERNAL for server faults, abort interrupts at once, one open per failed open, unary SERVER_TIMEOUT, encode first, object cause; chooseProtocol in protocol-range.ts).

## Next step
- Re-review of the fixes, then land into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- preview vitest `test/ws-client.test.ts test/wire.test.ts` (no fin-node build): 35 passed.
- preview `tsc --noEmit` (tsconfig.json, tsconfig.build.json): clean.
- finisherd vitest websocket, tickets, http-front: 38 passed.
- gates: the 37 node steps pass; cargo steps not run (disk at 25 GB; no Rust changed).
