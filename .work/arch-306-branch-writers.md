# arch-306-branch-writers (#306, arch D42)

Goal: branch writer membership; a parent adds a child as a co-writer of its root
(`agent.session.start {coWriter}`, `fin agent spawn --co-writer`); `BRANCH_IN_USE` a membership
check. Plan: `docs/superpowers/plans/2026-11-19-arch-same-branch.md` Task #306.
Status: design decided by Fable (no escalation); implementation not started.
Next step: implement test-first (plan steps), spec notes, full set + e2e, Codex review, land.
Blockers/questions: none. Parked overlap: `agent/runtime.ts` gets a one-line edit only.
Last verification: none yet.
