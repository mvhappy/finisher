# arch-312-plugin-handles — plugin protocol 1.0 and named handles (#312, arch D46)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 7: plugin protocol's own version
(`hello.plugin.protocol`), handles with roots from `FIN_PLUGIN_ROOT_<SCHEME>` (owner option B),
no host path on the plugin wire.

## Status
- Plan section written; design decided by Fable (2026-11-21).
- Split off: #440 (8C roots: in/out, model, runtime). Owner question: #439 (`HookProject.dir`).

## Next step
- A: wire and host side (fin-plugin-api handles/context, fin-jobs plugin_wire, fin-jobhost
  framing/writer, jobs/host.ts). B: SDKs, fake host, fixtures, finisherd env/context, specs.

## Blockers/questions
- #439 open with the owner; Task 7 proceeds without it (named exception in the no-path test).

## Last verification
- None yet.
