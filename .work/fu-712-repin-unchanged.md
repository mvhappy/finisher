# fu-712-repin-unchanged (#712)

## Goal
`fin fonts repin <key>` to the file the pin already holds commits nothing: `kind: unchanged`
with the `rev` of the head as read, no new rev, no record (as `asset reprobe`).

## Status
- Built: `Builder::unchanged_repin` (`builder_fonts.rs`), called from `finish_with`;
  `fonts::out::RepinOutput` (committed | unchanged | planned) as `fonts.repin`'s output;
  `fin-outputs.json` regenerated; spec note (sub-project 4, `fin` commands). Ready for review.

## Next step
- Coordinator lands this after `d54-t6-registry-modules`. Merge resolution: `registry_settings.rs`
  is deleted there; wrap d54's `fonts.repin` row in `crates/fin/src/registry/fonts.rs` with
  `output: output_of::<fonts::out::RepinOutput>()`, then `pnpm regen --merge`.

## Blockers/questions
- none (a `batch`/`apply` of an unchanged repin commits as before, in `StepsOutput`: by design)

## Last verification
- `cargo test -p fin`: all passed (cli_fonts incl. the #712 case and a one-line batch, cli_output_schema); clippy
  clean; `pnpm gates`: all 57 passed (re-run after the review fixes).
