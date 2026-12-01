# sp8i-t5-value-resolver (#895, 8I Task 5)
Goal: the pure value resolver, apps/finisherd/src/customise/{resolve,types}.ts (plan 2026-11-28-sub-project-8i-customisation.md Task 5).
Status: implemented; the 13 plan tests pass; stacked on sp8i-t2-schemas (#892, queued).
Next step: when #892 lands, merge integration, run pnpm gates + land-plan + fin-errors + touched tests, then `land submit --lane a --task 895 --skip-check`.
Blockers/questions: lands only after #892.
Last verification: customise-resolve.test.ts 18/18 (setup-free config in archive/), finisherd tsc, biome and check-private-door clean; Codex review findings 1–5 fixed.
