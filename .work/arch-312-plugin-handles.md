# arch-312-plugin-handles — plugin protocol 1.0 and named handles (#312, arch D46)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 7: plugin protocol's own version
(`hello.plugin.protocol`), handles with roots from `FIN_PLUGIN_ROOT_<SCHEME>` (owner option B),
no host path on the plugin wire.

## Status
- Plan section written; design decided by Fable (2026-11-21).
- Part A done (handles.rs, PluginContext handles, fin-jobs plugin_wire, jobhost hello check and
  start projection, exit mapping).
- Part B1 done (TS SDK hello/start/roots/file API by handle, family.ts roots env, probe and
  fin-plugin-test fixtures' hellos, fake host PluginStart + hello check + roots env).
- Split off: #440 (8C roots: in/out, model, runtime). Owner question: #439 (`HookProject.dir`).

## Next step
- B1: TS SDK hello/start/roots/file APIs, fixtures' hellos, family.ts env, fake host start.
- B2: Rust SDK file APIs by handle and roots (match TS: path refusal is
  `PLUGIN_PROTOCOL {reason: path, why, handle}`, `""` = a handle's root for list/file handles);
  specs; full set; review.

## Blockers/questions
- #439 open with the owner; Task 7 proceeds without it (named exception in the no-path test).

## Last verification
- B1: `npx vitest run apps/finisherd/test/plugins- apps/finisherd/test/jobs/ packages/plugin-sdk`
  52 files / 669 passed; `cargo test -p fin-plugin-test -p fin-plugin-sdk -p example-rust-tools` ok.
