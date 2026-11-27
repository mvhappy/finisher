# arch-323-details-server (D51 Task 4e, #323)

## Goal
Typed, closed `details` for the `server`, `auth`, `devices`, `library` and `review` codes
(plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Tasks 4a–4e).

## Status
- 105 of 136 typed; 31 Open with reasons beside their rows; plan line 4e written.
- Ready for the coordinator's merge into integration (expect conflicts in untyped.txt,
  DETAIL_KEYS and the generated contracts: `pnpm regen --merge`).

## Next step
- Coordinator: merge, regen, rerun strict on the merged tree.

## Blockers / questions
- Two non-strict failures outside this diff, not checked on base: `plugins-rights.test.ts`
  (agent `media.pcm` granted → PLUGIN_PERMISSION_DENIED), `console-plugin.test.ts` (search
  `incompatible` for `call:media.pcm`).

## Last verification
- Whole `fin` crate strict (`FIN_STRICT_ERRORS=1 FIN_REQUIRE_SERVER=1`): green after fixes.
- finisherd strict, 178 files in 31 batches: no refusals outside strict-errors.test.ts's own.
- fin-errors, fin-core events, catalogue_details, clippy (fin-errors, fin-core, fin), typecheck,
  regen no diff, check-{generated-types,file-size,commit-messages,error-ledger,rust-fmt}.
