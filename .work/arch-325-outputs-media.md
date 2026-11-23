# arch-325-outputs-media (D54 Task 4c, #325)

Goal: typed outputs for the `media`, `cache`, `fonts`, `job`, `library`, `diagnostics` and
`eval` groups (plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4).
Stacked on `arch-325-outputs-edit` (Task 4b), which merges after 4a.

Status: 36 ids typed (`commands/*_out.rs`), rows wired, export regenerated.

Next step: exercise every typed id in `crates/fin/tests/cli_output_schema.rs`.

Blockers/questions: disk on the build host is under 25 GB (other lanes' targets).

Last verification: registry_output unit tests pass; clippy clean.
