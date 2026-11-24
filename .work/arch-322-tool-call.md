# arch-322-tool-call

Goal: D51 Task 5 (#322): provider-neutral `toolCall` nodes, upcast at read, tolerant result kinds (plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Task 5).

Status: branch opened from integration; tests not yet written.

Next step: 5.1 failing tests, then 5.2 contracts -> tool-call.ts -> writer -> readers -> RPC edge.

Blockers/questions:
- `apps/finisherd/src/agent/rpc.ts` is also changed by `arch-309-predicates` (open); edit it last, re-merge after that lands.

Last verification: none yet.
