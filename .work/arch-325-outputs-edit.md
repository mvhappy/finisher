# arch-325-outputs-edit (D54 Task 4b, #325)

Goal: typed outputs for the edit groups (`asset` … `style`, and `batch`: `apply`, `batch`),
plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4. Stacked on
`arch-325-outputs-core` (Task 4a), which merges first.

Status: 57 ids typed, each exercised in `crates/fin/tests/cli_output_schema.rs`. Writes answer
one shared `WriteOutput<R>` (`commands/edit_out.rs`); `R`, each command's `resolved` part, is
in `item_out.rs` and `settings_out.rs`; the four scoped reads in `inspect_out.rs`.

Next step: review (Batch F2); then merge after Task 4a.

Blockers/questions: batch lines of `fonts.pin|repin|unpin` keep a `Value` part until Task 4c
types those commands (swap in its types then).

Last verification (2026-11-23, after merging 4a's review fixes): `cargo test -p fin` with
`FIN_REQUIRE_SERVER=1`, 701 passed, 1 failed (#559 only); clippy `-D warnings` clean;
`check-registry.mjs` clean; gates 52/52.
