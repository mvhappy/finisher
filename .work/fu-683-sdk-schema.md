# fu-683-sdk-schema

## Goal
#683: the TS plugin SDK stamps its ops with the model schema its ops are written in (10), and cannot drift again.

## Status
- `MODEL_SCHEMA` = 10 (core-types' `SCHEMA_VERSION`); `MODEL_SCHEMA satisfies typeof SCHEMA_VERSION` fails the typecheck on drift.
- Rust SDK needs nothing: `CommandOut::tx` stamps `fin_core::model::SCHEMA_VERSION`.
- Same line-64 edit as home/fu-720-accept (identical, merges cleanly).

## Next step
Review and merge into sp4c-edit-breadth; close #683 citing the merge.

## Blockers/questions
None.

## Last verification
plugin-sdk vitest 82 passed / 2 skipped; cargo test -p fin-plugin-sdk 43 passed; tsc -p packages/plugin-sdk clean (fails at 9 on purpose); pnpm gates all 57 passed.
