# arch-319-delivery

Goal: arch D50 / #319 Task 1 (plan `docs/superpowers/plans/2026-11-23-arch-client-additions.md`): `ClientContext` reaches the provider and the `userMessage` node on start, prompt, steer (live, queued run, held) and resume; returned steers keep typed text and context.

Status: implemented and verified (targeted); ready for the coordinator to land.

Next step: coordinator lands on `sp4c-edit-breadth` (integration moved since the branch point: fu-321 merge, no file overlap) and runs the full `pnpm test` / `pnpm e2e -- agent` set.

Blockers/questions: none.
- Open: #319's last comment still says delivery waits for 7G (issue comments were out of scope for this run).
- `pnpm --filter @finisher/contracts test`: error-catalogue fails on the branch point (#591, `PENDING_FULL`), unrelated to this change.

Last verification (2026-11-24): vitest agent-client-context + agent-rpc + agent-runtime 57/57; ten related agent/hooks files 220 passed, 1 skipped; finisherd tsc clean; gates 53/53.
