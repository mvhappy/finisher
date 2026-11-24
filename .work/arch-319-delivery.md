# arch-319-delivery

Goal: arch D50 / #319 Task 1 (plan `docs/superpowers/plans/2026-11-23-arch-client-additions.md`): `ClientContext` reaches the provider and the `userMessage` node on start, prompt, steer (live, queued run, held) and resume; returned steers keep typed text and context.

Status: implemented; review blockers fixed (returned steers read back from their stored node, no cap; a resume's explicit context wins, empty = none; built-in history replays a run's own steers only). Merged sp4c-edit-breadth at 5c89f12af. Ready for the coordinator to land.

Next step: coordinator lands on `sp4c-edit-breadth` and runs the full `pnpm test` / `pnpm e2e -- agent` set (incl. agent-claude-session, skipped here: no fake-claude build).

Blockers/questions: none.
- Open: #319's last comment still says delivery waits for 7G (issue comments were out of scope for this run).
- `pnpm --filter @finisher/contracts test`: error-catalogue fails on the branch point (#591, `PENDING_FULL`), unrelated to this change.

Last verification (2026-11-24): vitest agent-client-context + agent-rpc + agent-runtime + builtin-loop + compaction + builtin-images 152 passed, 1 skipped; child-resume + codex-session + hooks-context + hooks-session 53 passed (claude-session skipped, no fake-claude); finisherd tsc clean; gates 53/53.
