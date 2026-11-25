# fu-712-repin-unchanged (#712)

## Goal
`fin fonts repin <key>` to the file the pin already holds commits nothing: `kind: unchanged`
with the head's `rev`, no new rev, no record (as `asset reprobe`).

## Status
- Built: `Builder::unchanged_repin` (`builder_fonts.rs`), called from `finish_with`;
  `fonts::out::RepinOutput` (committed | unchanged | planned) as `fonts.repin`'s output;
  `fin-outputs.json` regenerated; spec note (sub-project 4, `fin` commands). Ready for review.

## Next step
- Review, then merge into `sp4c-edit-breadth`. On merging `d54-t6-registry-modules`, move
  the `fonts.repin` row's `RepinOutput` from `registry_settings.rs` into `registry/fonts.rs`.

## Blockers/questions
- A `batch`/`apply` of only unchanged repins still commits an empty tx (scope: the lone command).

## Last verification
- `cargo test -p fin`: all passed (cli_fonts incl. the #712 case, cli_output_schema); clippy
  clean; `pnpm gates`: all 57 passed.
