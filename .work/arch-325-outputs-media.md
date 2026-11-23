# arch-325-outputs-media (D54 Task 4c, #325)

Goal: typed outputs for the `media`, `cache`, `fonts`, `job`, `library`, `diagnostics` and
`eval` groups (plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4).
4a and 4b have landed on `sp4c-edit-breadth`, merged in here.

Status: 36 ids typed (`commands/*_out.rs`); 32 exercised in `cli_output_schema.rs`, 4 named
in its `UNRUN` (cache.gc, diagnostics.purge, diagnostics.consent: human-only; fonts.fetch:
the loopback font server, run by `cli_fonts.rs`). The font pins' batch parts are typed.

Next step: review (Batch F2); then merge into `sp4c-edit-breadth`.

Blockers/questions: output inconsistencies found go to an issue at merge (see the report).

Last verification (2026-11-24, after merging sp4c-edit-breadth): `cargo test -p fin` with
`FIN_REQUIRE_SERVER=1`, 702 passed, 5 failed: #559, and 4 cli_apply server start-up timeouts
under load (all pass on rerun); clippy `-D warnings` clean; `check-registry.mjs` clean; gates 53/53.
