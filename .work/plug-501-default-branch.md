# plug-501-default-branch

- Goal: #501: a where.branch rule sees the branch an RPC defaults to when the call omits it (plan Task 17).
- Status: implemented (RpcRule.branchDefault on 18 RPCs, rules.ts resolveFor), spec 7 §7.2 note; Codex review next.
- Next step: review, land.
- Blockers/questions: none. Follow-ups #533, #534 filed.
- Last verification: contracts scopes.test 18/18; finisherd agent-rules 29 (+1 skipped, needs fin), agent-rules-args, agent-command-of, plugins-commands-server 25/25; finisherd typecheck ok.
