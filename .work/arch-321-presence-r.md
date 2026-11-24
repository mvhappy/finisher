# arch-321-presence

Goal: D50 plan Task 7 (#321) with the Q18 amendment: presence contract, hub, RPCs; spec notes.

Status: review fixes in (no self-echo, per-connection rate, UTF-8 bound, tolerant view, focus-only refused); merged integration (handler modules); built and pushed (contract, hub, handlers, Connections.onClose, tests, spec 7.3,
hello fixture capabilities). Not merged.

Next step: owner/coordinator review; then rerun on a quiet host: the server-spawning suites
(reviews-auto-merge "every RPC tag on a real server", protocol, plugins-lifecycle, library/rpc).

Blockers/questions:
- This host (load 30-50) cannot build fin-node: local runs used a scratch vitest config without
  globalSetup and another worktree's test-hooks binary; server-spawning tests time out.
- hello fixture edited (two names added), not re-captured: it also lacks branch.seen(.ack)
  and workspace.list/gc from earlier branches; re-capture needs a native server.
- Real-server ws-client presence tests not written (RPC tests use the real chain in-process).

Last verification: vitest presence contracts/hub/rpc, scopes, contracts pkg, protected, chain,
challenges-device, plugins-scopes: pass except agent-command-of (pre-existing #657);
cargo test -p fin-core --test events 38 passed; finisherd tsc clean.
