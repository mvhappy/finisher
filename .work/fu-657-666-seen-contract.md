# fu-657-666-seen-contract

Goal: fix two integration regressions from the seen-rev work (#303, arch D41): #657 and #666.

Status:
- #657: `branch.seen`, `branch.seen.ack` added to `RPC_ONLY` (called by every `fin` read and the server's read-cursor code).
- #666: re-capture the rpc fixtures so `CONFLICT` pins `details.since` (in progress).

Next step: re-capture with `pnpm --filter finisherd capture-rpc-fixtures`, review the diff, run the verification set.

Blockers/questions: none.

Last verification: none yet.
