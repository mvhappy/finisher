# arch-323-details-server (D51 Task 4e, #323)

## Goal
Typed, closed `details` for the `server`, `auth`, `devices`, `library` and `review` codes
(plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Tasks 4a–4e).

## Status
- 105 of 136 typed; 31 Open with reasons beside their rows; plan line 4e written.
- Integration (`sp4c-edit-breadth`) merged in; review blockers B1–B3 fixed (plan line 4e, "Review").
- Ready for the coordinator's re-review and merge into integration.

## Next step
- Coordinator: re-review, merge, regen, rerun strict on the merged tree.

## Blockers / questions
- Two non-strict failures outside this diff, not checked on base: `plugins-rights.test.ts`
  (agent `media.pcm` granted → PLUGIN_PERMISSION_DENIED), `console-plugin.test.ts` (search
  `incompatible` for `call:media.pcm`).

## Last verification
- After the merge and B1–B3: fin-errors, fin-core events, catalogue_details, strict `fin`
  targets (cli_edit, cli_edit_online, cli_apply, cli_online, cli_seen_write, cli_idem_echo,
  cli_mask, cli_library, cli_asset_add, rpc_contract), fin-workers library_* and media_proxy,
  media_bound, finisherd analysis-run*, clippy (5 crates), typecheck, regen no diff, check-*.
- Not rerun after the merge: the whole `fin` crate and finisherd strict.
