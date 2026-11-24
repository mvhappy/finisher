# arch-322-tool-call

Goal: D51 Task 5 (#322): provider-neutral `toolCall` nodes, upcast at read, tolerant result kinds (plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Task 5).

Status: Task 5 implemented and specced (contracts `agent-nodes.ts`, finisherd `agent/tool-call.ts`, agent migration 0015); not merged.

Next step: review, then merge into integration. Task 6 (the journal's `agent.toolCall` v2) is separate.

Blockers/questions:
- `apps/finisherd/src/agent/rpc.ts` is also changed by `arch-309-predicates` (open): one line here (the watch stream's `clientItem`); re-merge after that lands.
- `ToolCommand.args` is `fin`'s hashed parse `{args: string[], flags: Record<string, string[]>}`, not the plan sketch's `Record<string, unknown>`: confirm in review.
- Migration 0015 raises the agent chain's `minReaderVersion` to 15 (an older server would rebuild a wrong history from v2 nodes): confirm in review.
- Failing on the base too: `agent-claude-account` (confirm_is_human_only_and_audited), `agent-console` (two `--kind` budget-card tests).
- e2e agent scenario not run: it builds release `fin`, which needs the third_party submodules (not checked out in this worktree).

Last verification (2026-11-24): contracts vitest 142/142; finisherd agent* + stream-tolerance + eval record pass but the base failures above (carve, subagents flaked under load, pass alone); typecheck clean; gates 51/53 (check-native-deps and the clippy step fail on the missing submodules).
