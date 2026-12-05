# sp8k-t10-surface-writes (Gitea #919, plan 8K Task 10)

## Goal
Surface writes through action references: `plugin.ui.act`, the shell's `plugin.ui.confirm`, `plugin.ui.actions`, `plugin.ui.card`, `plugin.ui.edit.set|list`; `clientContext` on `plugin.command.run`.

## Status
- Opus review (0e00a86a3) and re-review fixed: B2 c2f200d90; B1/O1/O2/O3/O5/nit 638952247; stateless-surface regression e00dce378; regen eed6d6a3d; gates (principal, private door, test wait) 80fdc3e86.
- Opus final check items: 2 e9c09edff, 4 b1829b57a, 1 ff04aab9e, 3 f294f2ad6.

## Next step
Verify the final commit: regen (commit its output), addon, tsc, fmt, Rust tests, every plugin test file, contracts, clippy, gates, red run on 0cddd3496 sources (queued as one detached run).

## Blockers/questions
- `pnpm gates` check-registry: `plugin.ui.act`/`plugin.ui.confirm` answer `plugin.command.run`'s untyped result; the #740 exception list only shrinks. With orch (#740 ruling); don't change the allow list until lane a relays it.

## Last verification
eed6d6a3d: regen, addon, tsc, fmt, Rust tests, clippy, confirm/mint (59), neighbours (560), contracts green; gates 4 of 66 failed (3 fixed in 80fdc3e86, the exception above).
