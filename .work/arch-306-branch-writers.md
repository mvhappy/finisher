# arch-306-branch-writers (#306, arch D42)

Goal: branch writer membership; a parent adds a child as a co-writer of its root
(`agent.session.start {coWriter}`, `fin agent spawn --co-writer`); `BRANCH_IN_USE` a membership
check. Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #306.
Status: implemented (claimRoot membership, childOf co-writer, rpc refusal, interim auto-merge
  guard, fin flag, contracts); spec notes in sub-project 7 §5.1/§5.4/§6.3/§6.5, sub-project 4
  §4.5/§4.9.3. Parked overlap: `agent/runtime.ts` one line (the `childOf` call).
Next step: land.
Blockers/questions: none. For #307: replace the interim `sharedRoot` guard; `branchReady` on a
  co-writer's end; archive vs live writers; maybe a `session_txs` index.
Last verification (2026-11-20): Codex review: 3 + 1 + 1 blockers fixed test-first (guard counts
  every other writer's record; co-writer joins only under a live parent; a failed co-writer spawn
  under an ended or deleted parent is ended); final re-review clean. Full set: gates 42/42; pnpm
  test 340 files; e2e pass; clippy 0; cargo test 5367 pass, cli_settings/cli_view failures were
  a concurrent `-p fin` rebuild (pass on re-run), family_test is #348 (passes alone).
