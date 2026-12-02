# sp8l-t7-file-rpc (#940, 8L Task 7)

## Goal
`plugin.file.run` / `plugin.file.list`, `fin plugin file ls|run`, `kind:fileCommands` consumable; stacked on sp8l-t6-file-export.

## Status
- Done (egress, after the t6 merge): `decided` from the chain (`authorizationIn`, `spendGrant`) into runImport/runExport, plugin-first naming, PLUGIN_RUNNING_CALLS, CALL_KINDS/AGENT_CALL_KINDS, `entryOfJob`.
- Done: features.rs (`kind:fileCommands` in HOST_FEATURES, `FILE_PUBLISH` derived only), RPC types (`protocol/file_rpc.rs`), contracts `rpc/plugin-files.ts`, `plugins/files/{registry,service,rpc}.ts`, wiring (one runner shared by kind and handlers), name history (TS `makeCommandsOf`, dev, Rust `commands_of_manifest`), `fin plugin file`, tests (plugin-file-rpc, fin plugin_file, fin-plugin-api).
- Import conflict is the error `CONFLICT` (not an outcome); import answer type `PluginFileImported` (ops x-stored).
- Probe fixture takes `args.script` (JSON string) as well as `args.probe`: manifest args cannot hold an open object.

## Next step
- Full verification on worker1: cargo test -p fin -p fin-plugin-api -p fin-errors, clippy, fmt, regen, tsc, vitest set, `node scripts/gates.mjs`.

## Blockers/questions
- None.

## Last verification
- Before the t6 merge: cargo test fin+plugin-api+errors, clippy, fmt, regen, tsc, vitest 178: pass. After: regen, tsc, vitest egress (2 files, 38), plugin-file-* + egress-bound/tick + plugins-commands (7 files, 140): pass. gates.mjs and full suites not run (pc-worker rule).
