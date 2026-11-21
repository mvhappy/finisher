# arch-300-host-features — host-API feature ids (#300, arch D39)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 6: feature ids per catalogue row,
`requires` in manifests, features announced in `PluginContext`; host stays 1.6.0 for additive steps.

## Status
- Steps 6.1–6.5 done; full set green on the first commits (coordinator).
- Review blockers fixed: one availability set (`PENDING_FEATURES`), `requires: null` refused;
  SDK gate holds only the newest entry to the table; spec summaries updated.

## Next step
- Re-review; land.
- On landing: file the registry search-prefilter issue and comment on #10 (texts in the report).

## Blockers/questions
- None.

## Last verification
- cargo test fin-plugin-api/-sdk/-test/-cli (190), fin-node/fin-registry/example (320): ok.
- vitest plugins-*, console-plugin, plugin-sdk, fin-node exports: 362 passed; gates ok.
