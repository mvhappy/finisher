# arch-306-branch-writers (#306, arch D42)

Goal: branch writer membership; a parent adds a child as a co-writer of its root
(`agent.session.start {coWriter}`, `fin agent spawn --co-writer`); `BRANCH_IN_USE` a membership
check. Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #306.
Status: implemented (claimRoot membership, childOf co-writer, rpc refusal, interim auto-merge
  guard, fin flag, contracts); spec notes in sub-project 7 §5.1/§5.4/§6.3/§6.5, sub-project 4
  §4.5/§4.9.3. Parked overlap: `agent/runtime.ts` one line (the `childOf` call).
Next step: full set + `pnpm e2e`, Codex review, land.
Blockers/questions: none. For #307: replace the interim `sharedRoot` guard; `branchReady` on a
  co-writer's end; archive vs live writers; maybe a `session_txs` index.
Last verification: targeted (implementer): agent-* vitest 105 files pass after an id-order fix;
  tsc finisherd+contracts clean; cargo test -p fin (bin, cli_idem_guard, cli_agent) and
  -p fin-core events pass; clippy -p fin -p fin-core clean; check-registry, file-size pass.
