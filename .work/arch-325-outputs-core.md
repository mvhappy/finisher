# arch-325-outputs-core (D54 Task 4a, #325)

Goal: typed outputs for the `project`, `read`, `branch`, `history`, `review`, `try` and
`meta` groups (plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4).

Status: 39 ids typed (types in `crates/fin/src/commands/*_out.rs`), each exercised in
`crates/fin/tests/cli_output_schema.rs`. `schema` and `schema.param` stay untyped (see
`meta_out.rs`: JSON Schema's `deprecated: true` meets the D54 envelope; `fin schema param`
runs as `schema`).

Next step: full verification (`cargo test -p fin`, clippy, `node scripts/gates.mjs`), then
hand back for review.

Blockers/questions: the `schema` collision needs a decision (envelope or output change).

Last verification: clippy clean; `cli_output_schema` passes; full `cargo test -p fin` passed
before the last table edits except #559.
