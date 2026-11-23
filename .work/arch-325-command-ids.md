# arch-325-command-ids

Goal: D54 Task 1 (#325): stable command ids, command aliases and resolution, as adjusted for owner answers Q11, Q12 (`docs/superpowers/plans/2026-11-23-arch-fin-commands.md`).

## Status
- Done: plan adjusted (Q11, Q12, #541; owner decisions (a)-(c): aliases retire at the next major release only); 7G plan Batch F; core rows moved to `registry_core.rs`; ids, aliases, resolver, `COMMAND_RETIRED`, export, `ALIAS_BEFORE_FIRST_RELEASE`; spec text.
- Awaiting coordinator review and merge into `sp4c-edit-breadth`.

## Next step
- Coordinator: review, then merge; this file is deleted by the merge commit.

## Blockers/questions
- `COMMAND_RETIRED` needs its fin-errors row and classes.txt line once arch-323-error-catalogue (D51 Task 1) lands; whichever merges second adds it.

## Last verification (2026-11-23, after merging sp4c-edit-breadth)
- `cargo test -p fin registry`; `--test cli_alias --test cli_schema_registry --test cli_batch --test cli_apply --test cli_guide` (FIN_REQUIRE_SERVER=1): pass.
- `cargo clippy -p fin --all-targets -- -D warnings`: clean.
- `node --test scripts/check-registry.test.mjs` (7), `node scripts/check-registry.mjs`: pass.
- `node scripts/gates.mjs` (33 GB free after cleaning this lane's target dir): 49 of 50; `check-clippy-config` fails on fin-node analysis tests from the integration branch (#549), not this branch.
