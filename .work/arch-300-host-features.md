# arch-300-host-features — host-API feature ids (#300, arch D39)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 6: feature ids per catalogue row,
`requires` in manifests, features announced in `PluginContext`; host stays 1.6.0 for additive steps.

## Status
- Steps 6.1–6.5 done; full set green on the first commits.
- Review 1 blockers fixed (one availability set, `requires: null`); re-review blocker fixed:
  content-pack enable runs the manifest check (`manifest-check.ts`, host-dependent errors only).
- Re-review 3 blockers fixed: bundled restore and plan approval run the manifest check (#435).
- Issue #428 filed (registry prefilter); #10 commented; #435 closes with the merge.

## Next step
- Full set; Codex re-review of the content-pack fix; land.

## Blockers/questions
- None.

## Last verification
- 2026-11-21: vitest plugins-*, console-plugin 300/300; finisherd typecheck; fin-plugin-sdk
  public_api 6/6 and clippy clean.
