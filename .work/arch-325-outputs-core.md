# arch-325-outputs-core (D54 Task 4a, #325)

Goal: typed outputs for the `project`, `read`, `branch`, `history`, `review`, `try` and
`meta` groups (plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4).

Status: 39 ids typed (types in `crates/fin/src/commands/*_out.rs`), each exercised in
`crates/fin/tests/cli_output_schema.rs`. `schema` and `schema.param` stay untyped (see
`meta_out.rs`: JSON Schema's `deprecated: true` meets the D54 envelope; `fin schema param`
runs as `schema`).

Next step: review (Batch F2); then merge into `sp4c-edit-breadth`.

Blockers/questions: the `schema` collision needs a decision (envelope or output change).

Last verification (2026-11-23): `cargo test -p fin` with `FIN_REQUIRE_SERVER=1`, 699 passed, 1
failed (#559 only); clippy `-D warnings` clean; `check-registry.mjs` clean; gates 52/52.
