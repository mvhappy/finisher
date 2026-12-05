# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Opus review (0e00a86a3) and re-review fixed: B2 c2f200d90; B1/O1/O2/O3/O5/nit 638952247; stateless-surface regression e00dce378; regen eed6d6a3d; gates (principal, private door, test wait) 80fdc3e86.
- Opus final check items: 2 e9c09edff, 4 b1829b57a, 1 ff04aab9e, 3 f294f2ad6; #740 ruling: APPROVALS e61b182d3, allow entries fd46f3e8a, type pins da9bdd9f4; core-types regen da6ba1545; pin test schema c7315b105.

## Next step
Land presubmit of cb0b4edb3 refused: integration merged (6852e9d3f); DETAIL_KEYS 14b297a03; #740 count test ea8b7686c; flakes #1243/#1244 quarantined. Lane a resubmits after the verification below.

## Blockers/questions
None.

## Last verification
da6ba1545: gates 66/66, every plugin test file green but the pin test's schema (fixed c7315b105). Merged tree: catalogue_details, fin-core events, output-conventions, quarantine check, regen, tsc, gates (one detached run).
