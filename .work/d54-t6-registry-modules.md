# d54-t6-registry-modules (D54 Task 6, #325, #230)

Pushed as `home/d54-t6-registry-modules` (local branch name differs; push with `HEAD:`).

## Goal
One module per feature holds a command's whole row (plan `2026-11-23-arch-fin-commands.md`
Task 6, "As built" there; arch spec D54 row and §9 item 12). Exports byte-identical.

## Status
- Steps 6.1–6.4 built; Batch F3 review fixes done: samples and examples in the row, the
  `steps!` test, `ORDER` = lowest `ord` test, plan and spec updated.
- Output types (with their `steps!` line and `EXERCISED` invocation) stay shared: Gitea #765.

## Next step
- Coordinator: confirm `EXERCISED` (`cli_output_schema.rs`) counts under the output-type
  exception (#765), then merge into `sp4c-edit-breadth` (owner).

## Blockers/questions
- `EXERCISED` is a fifth shared list the add-a-command experiment found (an ordered live
  scenario, not foldable into a row as is); filed under #765 pending that confirmation.

## Notes
- Bisect (Batch F3 review): the generated index drifts from `25baeb673` to `4b9521a2f`;
  `ba70a336a` fixed the emitter's mod-line order. Builds and tests pass across that span.

## Last verification (2026-11-25, after merging sp4c-edit-breadth c4a37257c)
- `cargo test -p fin registry`, `--bin fin -- lines apply output schema main`,
  `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast`, `fin-core --test events`,
  registries node tests, `check-registries`, `check-registry`, `pnpm regen` (no diff), clippy
  fin+fin-core `--all-targets --features fin-store/test-hooks -D warnings`, `gates.mjs`
  (57/57): all pass. `fin schema --registry|--outputs|--flags`, `schema commands` and the map
  byte-identical to dc22eed8f.
