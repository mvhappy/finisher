# arch-325-command-ids

Goal: D54 Task 1 (#325): stable command ids, command aliases and resolution, as adjusted for owner answers Q11, Q12 (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`).

## Status
- Done: plan adjusted (Q11, Q12, #541); 7G plan Batch F; core rows moved to `registry_core.rs`; ids, aliases, resolver, `COMMAND_RETIRED`, export, `ALIAS_BEFORE_FIRST_RELEASE`; spec text.
- Awaiting coordinator review and merge into `sp4c-edit-breadth`.

## Next step
- Coordinator: review, then merge; this file is deleted by the merge commit.

## Blockers/questions
- `node scripts/gates.mjs` not run in full: under 25 GB free on the build host (it builds every crate and the wasm targets). Run it where there is room.
- Owner: does Q12 also defer Task 3's output history differ to #541 (plan, Task 3 note)?
- #539 and #541 overlap (both "switch on the rename gate at the first public release"): close one.

## Last verification (2026-11-23)
- `cargo test -p fin registry`; `--test cli_alias --test cli_schema_registry --test cli_batch --test cli_apply --test cli_guide` (FIN_REQUIRE_SERVER=1); `cargo test -p fin diag`, `lines`; `cargo test -p fin-core names`: pass.
- `cargo clippy -p fin --all-targets -- -D warnings`: clean. `cargo fmt --check`: clean.
- `node --test scripts/check-registry.test.mjs`, `node scripts/check-registry.mjs`: pass.
- vitest `packages/contracts` (102), finisherd `console.test.ts` (26), `agent-command-of.test.ts`: pass.
