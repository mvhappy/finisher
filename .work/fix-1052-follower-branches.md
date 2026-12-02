# fix-1052-follower-branches
Goal: #1052 history.test.ts follower dry-run test sees 1 branch, not 2, under load.
Status: cause (a), test waited on `main`'s head only; export writes main's merge segment before feature's (Decision 10) and import never stalls on an unknown merge source, so a pass in between is legal. Test now waits for both.
Next step: land (resubmitted)
Blockers/questions: none
Last verification: merged with integration: history.test.ts 5x16/16, pnpm gates 65/65
