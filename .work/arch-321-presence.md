# arch-321-presence

Goal: D50 plan Task 7 (#321) with the Q18 amendment: presence contract, hub, RPCs; spec notes.

Status: contract (`presence.ts`, `rpc/presence.ts`), hub, handlers, Connections.onClose, tests in.
Spec 7.3 and hello fixture pending.

Next step: spec text (control-plane §9/§4/§11, arch §6.6/§17); hello fixture; gates.

Blockers/questions:
- The native fin-node build cannot finish on this host under load: local test runs use a scratch
  vitest config without globalSetup and another worktree's test-hooks binary.
- Real-server (ws-client) tests not written: RPC tests go through the real chain in-process.

Last verification: vitest presence (contracts, hub, rpc), scopes, contracts package: pass
(except agent-command-of every_rpc_is_named_or_rpc_only: pre-existing #657).
