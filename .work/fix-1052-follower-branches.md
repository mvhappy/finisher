# fix-1052-follower-branches
Goal: #1052 history.test.ts follower dry-run test sees 1 branch, not 2, under load.
Status: cause (a), test waited on `main`'s head only; export writes main's merge segment before feature's (Decision 10) and import never stalls on an unknown merge source, so a pass in between is legal. Test now waits for both.
Next step: build test binary, run history.test.ts (+ stress), gates, review, land.
Blockers/questions: lane f lands a #1052 quarantine entry (f-quarantine-1051); merge it and remove that entry from scripts/flaky-quarantine.json here before land
Last verification: history.test.ts dry-run test 15/15 + full file 16/16 under heavy; review: no blockers
