# arch-317-ws-client

Goal: plan 2026-11-23-arch-client-gates Task 1 (#317, arch D49): the browser's RPC client over the wire `fin` speaks.

## Status
- wire.ts, ws-client.ts, ClientRpc (rpc.ts), index exports, spec notes (media §12, control-plane §3.6): done.
- Tests: wire.test.ts, ws-client.test.ts against test/support/ws-server.ts.

## Next step
- Re-run the clippy gate once the host has 25 GB free.
- Codex review of batch 1 (with Task 2), then land into sp4c-edit-breadth.

## Blockers/questions
- The build host's disk filled up during the gates (other lanes); the clippy gate could not build.

## Last verification
- `pnpm --filter @finisher/preview test`: 53 passed, 1 skipped (existing skip).
- preview `tsc --noEmit` (tsconfig.json, tsconfig.build.json): clean.
- `node scripts/gates.mjs`: 49 of 50 pass; clippy failed on a full disk (no Rust changed).
