# l4-100-exit-codes

## Goal
#100 (with #669 folded in): every code the server or fin raises has a catalogue row;
LIBRARY_ROOT_SUSPECT, ROOT_DROP_SUSPECT, WATCH_LIMIT exit 5; strict mode and fin's
finish() refuse a code with no row; a gate fails on a raised code with no row.

## Status
- 89 rows added (86 internal, 3 unavailable), untyped via `uncatalogued` breaks (#100).
- Gate `crates/fin-errors/tests/raised.rs` + `tests/data/not_codes.txt` (17 non-codes).
- Strict refusal: `apps/finisherd/src/strict-errors.ts`, `crates/fin/tests/support/mod.rs`,
  `crates/fin/tests/cli_offline.rs`. Specs updated (arch §19, control-plane §7.8).

## Next step
- Coordinator review, then merge into sp4c-edit-breadth (closes #100; #669 already closed).

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-errors` 17 passed; `-p fin --test catalogue_details --test cli_offline` 20
  passed; `-p fin --bins output` 32 passed; clippy -D warnings (fin-errors) clean; fmt clean.
- vitest: strict-errors + 15 files sending fake codes: 268 passed; finisherd tsc clean;
  check-error-ledger (461 codes), check-generated-types, check-file-size pass.
- Not run: full finisherd suite and fin integration suites under the new strict refusal.
