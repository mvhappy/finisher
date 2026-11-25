# fu-740-typed-outputs

## Goal
Gitea #740 (output typing) with #771 (the second sanctioned pre-release pass: the media results'
clashing keys renamed at the wire), and the #740 review's findings (B1-B3, S1-S4, O1, O2, O4).

## Status
- Review fixes in: the root check, stored-marker places, the RPC answers typed (B2), the render
  report renamed (B1), `kept` pass-throughs with byte tests (S2), the contracts config (S3).

## Next step
- Coordinator: decide the pins below, then review and land the branch; close #740 and #771 after.

## Blockers/questions
- Coordinator: `media.look`, `media.listen`, `media.render` keep an untagged root union (the
  request picks the branch); pinned `OUTPUT_UNION_TAG (root)`, or add a tag (a byte change)?
- Coordinator: seven answers pinned at `(root)` because their generated types clash with other
  outputs' keys (`diagnostics.export`, `fonts.catalog`, `jobs.workers`, `media.frames`,
  `media.previewFrames`, `plugin.command.run`, `plugin.plan`); renames are the owner's call.
- Coordinator: `media.capabilities` now answers `workerInfo` (fin's #571 name) instead of `worker`.

## Last verification
- See the latest commit's report; rerun: `node --test scripts/output-conventions.test.mjs
  scripts/check-registry.test.mjs`, `FIN_GATE_BASE=home/sp4c-edit-breadth node
  scripts/check-registry.mjs`, `cd packages/contracts && npx vitest run`.
