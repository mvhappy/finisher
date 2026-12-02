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

- Review round 1 fixed: device `out` confined (chain `outFile` resolver + `project.write`), registry row `plugin.file`→`plugin.file.run` (registry.json edited by hand: regen must be a fixpoint), imports routed by `probe.ts` `routeOf` (catalogued library files), `_RequestMatches` compares shapes, `dryRun:false` doc, agent e2e (grant spent once, remembered allow).

## Blockers/questions
- None.

## Last verification
- Round 1, light only: tsc; vitest 11 files 188 (plugin-file-*, sources, agent-command-of, egress, chain-asset-paths, device-roots, plugins-commands); contracts vitest 269. Not run: cargo (registry row), regen fixpoint, gates, full vitest.
