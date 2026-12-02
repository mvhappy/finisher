# sp8l-t7-file-rpc (#940, 8L Task 7)

## Goal
`plugin.file.run` / `plugin.file.list`, `fin plugin file ls|run`, `kind:fileCommands` consumable; stacked on sp8l-t6-file-export.

## Status
- Done: features.rs (`kind:fileCommands` in HOST_FEATURES, `FILE_PUBLISH` derived only), RPC types (`protocol/file_rpc.rs`), contracts `rpc/plugin-files.ts`, `plugins/files/{registry,service,rpc}.ts`, wiring (one runner shared by kind and handlers), name history (TS `makeCommandsOf`, dev, Rust `commands_of_manifest`), `fin plugin file`, tests (plugin-file-rpc, fin plugin_file, fin-plugin-api).
- Import conflict is the error `CONFLICT` (not an outcome); import answer type `PluginFileImported` (ops x-stored).
- Probe fixture takes `args.script` (JSON string) as well as `args.probe`: manifest args cannot hold an open object.

## Next step
- Blocked: the merge of home/sp8l-t6-file-export was denied by the permission classifier (the go-ahead came from the lane owner, not the user); needs the user to allow it or run it.
- On "merge t6": merge it, then wire the egress decision: `decided` on runImport/runExport (`authorizationIn`, `spendGrant`), command-of.ts plugin-first name, PLUGIN_RUNNING_CALLS, SITES, CALL_KINDS/AGENT_CALL_KINDS (`plugin.file`), `entryOfJob` for file jobs (program.ts), paths + MCP test rows.

## Blockers/questions
- None.

## Last verification
- cargo test fin+fin-plugin-api+fin-errors, clippy -D warnings, fmt, regen, tsc, vitest 12 files 178 tests: pass (before the t6 merge); gates.mjs not run yet.
