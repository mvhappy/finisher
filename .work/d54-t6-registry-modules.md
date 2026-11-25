# d54-t6-registry-modules (D54 Task 6, #325, #230)

Pushed as `home/d54-t6-registry-modules` (local branch name differs; push with `HEAD:`).

## Goal
One module per feature holds a command's whole row (plan `2026-11-23-arch-fin-commands.md`
Task 6): `crates/fin/src/registry/<group>.rs` with `ORDER`, `COMMANDS`, `ROWS`; generated index
`registry/index_gen.rs`; `CLI_COMMANDS`/`CLI_FLAGS` mirrored into `names_cli_gen.rs` from
`registry.json` and `fin-flags.json`; `SEES` folds into the row. Exports byte-identical.

## Status
- Steps 6.1–6.4 built; 37 feature modules; old row tables removed. Ready for Batch F3 review.

## Next step
- Batch F3 review (Codex): outputs identical; a sample command touches one feature file plus
  generated files. Then merge into `sp4c-edit-breadth` (owner).

## Blockers/questions
- none

## Last verification (2026-11-25, after merging sp4c-edit-breadth fe033cbe5)
- `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast`, `cargo test -p fin-core --test events`,
  `node --test scripts/registries/*.test.mjs scripts/check-registry.test.mjs` (45),
  `check-registries`, `check-registry`, `pnpm regen` (no diff), clippy fin+fin-core
  `--all-targets --features fin-store/test-hooks -D warnings`, finisherd `tsc`, `gates.mjs`
  (57/57): all pass.
