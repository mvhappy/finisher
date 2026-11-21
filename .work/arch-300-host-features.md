# arch-300-host-features — host-API feature ids (#300, arch D39)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 6: feature ids per catalogue row,
`requires` in manifests, features announced in `PluginContext`; host stays 1.6.0 for additive steps.

## Status
- Steps 6.1–6.5 done. Review rounds fixed: one availability set, `requires: null`, enable
  checks (`manifest-check.ts`, fail-closed for every plugin) at console/RPC enable, bundled
  restore (refusal shown in the bundled status) and plan approval (#435).
- Filed: #428 (registry prefilter), #436 (load flakes), #437 (dev-mode recheck); #10 commented.

## Next step
- Land; close #300 and #435 citing the merge.

## Blockers/questions
- None.

## Last verification
- Full set (fs4): cargo test, clippy ok; pnpm test 4 load flakes pass alone (#436).
- vitest plugins-*, console-plugin 303/303 after the last fix; typecheck clean.
- 2026-11-21: vitest plugins-*, console-plugin 300/300; finisherd typecheck; fin-plugin-sdk
  public_api 6/6 and clippy clean.
