# fu-725-plugin-floor (#725)

## Goal
A plugin's `project.snapshot` carries the reader floor (`minModelSchemaVersion`) as
`snapshot.get` does, through fin-store's `served_project` (arch D39, #637).

## Status
- Fix: fin-node `plugin_redact_project` serves the redacted project via `served_project`.
- Tests: fin-node `plugin_redact_project_floor`; fin-plugin-sdk
  `the_reader_floor_reads_as_part_of_the_snapshot`.

## Next step
- Owner/integrator: merge into sp4c-edit-breadth.

## Blockers/questions
- fin-plugin-test's fake host (`fixtures.rs` `Snapshot::of`) still pages the project
  without the floor; it has no fin-store dependency (would pull rusqlite). Owner choice.

## Last verification
- Base: plugins-calls 2 failed/17 passed (missing "minModelSchemaVersion": 9); fixed: 7
  plugin vitest files 78/78; cargo test -p fin-plugin-sdk 44 passed; clippy fin-node +
  fin-plugin-sdk (fin-store/test-hooks) clean. Workers copied from another build.
