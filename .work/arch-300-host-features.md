# arch-300-host-features — host-API feature ids (#300, arch D39)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 6: feature ids per catalogue row,
`requires` in manifests, features announced in `PluginContext`; host stays 1.6.0 for additive steps.

## Status
- Steps 6.1–6.5 done (code, TS host, SDKs, manifests, surface gate, specs, plan scope).
- 6.6: targeted tests, clippy, finisherd typecheck and gates pass; full set and e2e not run.

## Next step
- Full workspace test set and e2e; review; land.
- On landing: file the registry search-prefilter issue and comment on #10 (texts in the report).

## Blockers/questions
- Grammar vs `model:<Type.member>`: the decided name grammar starts lowercase, so an
  uppercase type (`model:Asset.pins`) is refused; confirm a member id is lowercased.

## Last verification
- cargo test fin-plugin-api/-sdk/-test/-cli, fin-node, fin-registry, example-rust-tools: ok.
- vitest plugins-*, console-plugin, plugin-sdk, fin-node exports: 362 passed.
