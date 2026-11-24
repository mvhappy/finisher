# fu-657-666-seen-contract

Goal: fix two integration regressions from the seen-rev work (#303, arch D41): #657 and #666.

Status:
- #657: `branch.seen`, `branch.seen.ack` added to `RPC_ONLY` (called by every `fin` read and the server's read-cursor code).
- #666: fixtures re-captured; `conflict`, `hello`, `project-rebuild` kept (run-noise-only files restored).

Next step: owner review and merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: agent-command-of vitest 17/17, rpc_contract 2/2 (FIN_REQUIRE_SERVER=1), finisherd typecheck clean.
