# l4-100-exit-codes

## Goal
#100 (with #669 folded in): every code the server or fin raises has a catalogue row;
LIBRARY_ROOT_SUSPECT, ROOT_DROP_SUSPECT, WATCH_LIMIT exit 5; strict mode and fin's
finish() refuse a code with no row; a gate fails on a raised code with no row.

## Status
- 92 rows (89 internal, 3 unavailable), untyped via `uncatalogued` breaks (#100).
- Gate `crates/fin-errors/tests/raised.rs`: raise forms + every value position (review round);
  `tests/data/not_codes.txt` is per file (CODE, path, reason), 166 lines.
- Strict refusal: `apps/finisherd/src/strict-errors.ts`, `crates/fin/tests/support/mod.rs`,
  `crates/fin/tests/cli_offline.rs`. Specs updated (arch §19, control-plane §7.8).

## Next step
- Coordinator review, then merge. #100's close text must say: WATCH_LIMIT is a `watchReason`,
  never sent as an error (siblings ENOSPC/EACCES/EMFILE/WATCH_ROOT_GONE are reasons, not codes).

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-errors` 5 suites ok; `-p fin --test catalogue_details --test cli_offline` 20
  passed; clippy -D warnings (fin-errors) clean; fmt clean; finisherd tsc clean.
- vitest: strict-errors + 15 files (268 passed); credentials-review + plugins-models-enable
  (17 passed, 1 skipped). check-error-ledger (464), check-generated-types, check-file-size,
  check-commit-messages pass.
- Not run: full finisherd suite and fin integration suites under the strict refusal.
