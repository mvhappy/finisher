# sp8l-t7-file-rpc (#940, 8L Task 7)

## Goal
`plugin.file.run` / `plugin.file.list`, `fin plugin file ls|run`, `kind:fileCommands` consumable; stacked on sp8l-t6-file-export.

## Status
- Done (egress, after the t6 merge): `decided` from the chain (`authorizationIn`, `spendGrant`) into runImport/runExport, plugin-first naming, PLUGIN_RUNNING_CALLS, CALL_KINDS/AGENT_CALL_KINDS, `entryOfJob`.
- Done: features.rs (`kind:fileCommands` in HOST_FEATURES, `FILE_PUBLISH` derived only), RPC types (`protocol/file_rpc.rs`), contracts `rpc/plugin-files.ts`, `plugins/files/{registry,service,rpc}.ts`, wiring (one runner shared by kind and handlers), name history (TS `makeCommandsOf`, dev, Rust `commands_of_manifest`), `fin plugin file`, tests (plugin-file-rpc, fin plugin_file, fin-plugin-api).
- Import conflict is the error `CONFLICT` (not an outcome); import answer type `PluginFileImported` (ops x-stored).
- Probe fixture takes `args.script` (JSON string) as well as `args.probe`: manifest args cannot hold an open object.

## Next step
- `land submit --lane d --remote home --task 940` (presubmit runs land-check on the merged commit); then `land wait`.

## Blockers/questions
- None.

## Last verification
- Integration merged (5 union conflicts; file commands set the new CommandContribution fields to None); regen --merge clean. Before the merge, the full run passed cargo (fin, fin-plugin-api, fin-errors), fmt, clippy, regen, tsc; vitest 4 fails outside this diff (agent-cli-hermetic x2, qos-promote, warm-review), gates 2 of 66 (crate registry unreachable).
