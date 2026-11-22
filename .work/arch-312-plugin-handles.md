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
- Part B2 done (Rust SDK roots.rs + Host open/list/remove/input/output by handle; specs as built;
  plan 7.1-7.5 checked).
- Split off: #440 (8C roots: in/out, model, runtime). Owner question: #439 (`HookProject.dir`).

## Next step
- Full set (after merging integration with P3's confinement; family.ts conflict resolved);
  Codex review; land; close #312 citing #440.

## Blockers/questions
- #439 open with the owner; Task 7 proceeds without it (named exception in the no-path test).

## Last verification
- B2: `cargo test -p fin-plugin-sdk -p fin-plugin-test -p fin-plugin-api -p fin-jobs
  -p example-rust-tools` ok; clippy on those `--all-targets -D warnings` clean;
  `node scripts/gates.mjs` 50/50; `npx vitest run apps/finisherd/test/plugins- packages/plugin-sdk`
  24 files / 366 passed.
