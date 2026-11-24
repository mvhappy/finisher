# arch-325-outputs-agent (#325 Task 4d)

Goal: typed outputs for the `plugin`, `registry`, `approval`, `agent` and `session` groups
(plan `docs/superpowers/plans/2026-11-23-arch-fin-commands.md`, Tasks 3-4), from
`sp4c-edit-breadth` after 4a-4c landed.

Status: 28 ids typed (`commands/plugin_out.rs`, `commands/agent_out.rs`); `help @<pub>/<name>`
reuses `plugin commands`' entry type. 20 exercised in `cli_output_schema.rs`, 8 in its `UNRUN`
(plugin install/update/rm/enable/disable, registry add/rm/forget: human-only).
`untyped-outputs.txt` holds only `schema` and `schema.param` (#571).

Next step: review (Batch F2); then merge into `sp4c-edit-breadth`.

Blockers/questions: output inconsistencies found go to an issue at merge (see the report).

Last verification (2026-11-24): `cargo test -p fin --no-fail-fast` with `FIN_REQUIRE_SERVER=1`,
706 passed, 1 failed (#559); clippy `-D warnings` clean; `check-registry.mjs` clean; gates 53/53.
