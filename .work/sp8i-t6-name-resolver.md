# sp8i-t6-name-resolver (#896, 8I Task 6)
Goal: the name resolver and the provider default, apps/finisherd/src/customise/names.ts (8I plan Task 6).
Status: implemented; 12 tests pass (the 11 named + the bundled-tree duplicate check); plan notes for T5/T6/T7/T10 committed; stacked on sp8i-t5-value-resolver (#895, queued).
Next step: Codex review; when #895 lands, merge integration, verify (pnpm gates, land-plan, fin-errors, touched tests), drop this file, `land submit --lane a --task 896 --skip-check`.
Blockers/questions: lands only after #895.
Last verification: customise-*.test.ts 30/30 (setup-free config in archive/), finisherd tsc, biome, check-private-door and check-principal-kind clean.
