# sp7g-d9-model

## Goal
Plan 7G Task 9: `asset.update` in the model (schema 8, DB 10 `m0010_asset_update`), owner
decisions OD3, OD11 (pins follow the file), OD12 (one op; format changes refused); as built
in spec 7 §11.1, arch §8.5 and the plan's Decision 11.

## Status
- Merged: `sp7g-a1-groundwork` (d718df8a), `sp7g-d9h-rerun-mode` (8358ddd2, at 64e72b09),
  integration `sp4c-edit-breadth` (2e6883ca, at ef0f3fe1; TASKS.md deletion kept; no
  schema or migration collision). Two-hop tests un-ignored and passing (ef4bf47d).

## Sub-project 7G: workspace artifacts and the full `fin` (tracker, this branch)
- [x] Task 9: `asset.update` in the model. Mutants: inverse restores only `path`: killed
  by `update_inverse_restores`, `update_replaces_fields_keeps_id`,
  `merge_and_cherry_pick_carry_update`, `update_lottie_slots_missing`; `tooShort` compares
  the asset's old duration: killed by `update_too_short_refused`, `update_rebase_footprint`.

## Next step
- **Ready for review/merge** (full set green at d053052d).

## Blockers/questions
- `home/sp6e-j` also takes host API 1.5.0 (schema 7): the second to land takes 1.6
  (`HOST_API`, `PLUGIN_HOST_API`, the `MODEL_SCHEMAS` row) — coordinator's call.
- The 7G batch table and Task 1's tick (map 1,014 tokens, margin 486) were in the retired
  TASKS.md; they belong to `sp7g-a1-groundwork`'s handoff.
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- Full set at d053052d (merged head: rerun-mode, integration 2e6883ca, two-hop tests on;
  pinned 1.99.1; `thorvg` submodule initialised): fmt, clippy PASS; workspace tests 5388
  pass, 1 FAIL `fin-workers` `host_common::result_then_immediate_exit_is_success`
  (load flake: EAGAIN/timeout, passes alone here and on integration 27ed9895; #267);
  `pnpm test` 5320/0 (a first run under load hung, its 5 failing files pass alone);
  gates 41/41; e2e PASS (4 of 20 skipped, no GPU); sandbox:suite 63/0; final
  `pnpm test` 5320/0.
