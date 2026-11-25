# fu-l2-731-gc

Goal: #731 owner decisions: (a) workspace tombstones + `agent.session.delete {gcWorkspace}`; (b) built-in managed ask on non-person gc deletions.

Status: built, review fixes committed, integration merged in (tombstones renumbered to agent 0019, format 19); not merged.

Next step: review, then merge into the integration branch (the merge deletes this file; close #731 citing it).

Blockers/questions: none.

Last verification (2026-11-25, after review fixes, plus agent-trust/eval-tag/console and `pnpm e2e workspace`; agent-console's two budget `--kind` tests fail on the base commit too): vitest workspace-*, agent-rules*, agent-remember-*, agent-approvals, agent-store, agent-session*, agent-roles, agent-grants, packages/contracts: 40 files pass; tsc finisherd + contracts clean; cargo test -p fin cli_workspace + cli_output_schema pass; gates 56/56.
