# d54-t6-registry-modules (D54 Task 6, #325, #230)

Pushed as `home/d54-t6-registry-modules` (local branch name differs; push with `HEAD:`).

## Goal
One module per feature holds a command's whole row (plan `2026-11-23-arch-fin-commands.md`
Task 6): `crates/fin/src/registry/<group>.rs` with `ORDER`, `COMMANDS`, `ROWS`; generated index
`registry/index_gen.rs`; `CLI_COMMANDS`/`CLI_FLAGS` mirrored into `names_cli_gen.rs` from
`registry.json` and the new `fin-flags.json`; `SEES` folds into the row. Exports byte-identical.

## Status
- 6.1 `ord` on every row, `commands()` sorts by `(ord, name)`: done.

## Next step
- `fin schema --flags` and `packages/contracts/fin-flags.json` (check-registry writes it).
- Fold PATH_ARGS, flag_guard lists and SEES into the rows (in place).
- Emitter `scripts/registries/fin-commands.mjs`; then move one group per commit.

## Blockers/questions
- none

## Last verification
- `cargo test -p fin --bin fin registry` ok; pinned outputs identical (registry, outputs, map,
  schema commands, help per group, schema/--output per command).
