# sp8i-t2-schemas (#892, 8I Task 2)
Goal: settings, profiles, suggestions schemas and the layer documents (plan 2026-11-28-sub-project-8i-customisation.md Task 2).
Status: implemented, regenerated, Codex-reviewed; all four review findings fixed (worst case, exact ints, own keys, null filter).
Next step: once T3 (#893) lands, merge integration in, then `land submit --lane a --task 892` from a Linux host.
Blockers/questions: waits on #893 landing.
Last verification: fin-plugin-api tests green; with customise::check disabled 7 schema tests fail; clippy clean; regen committed.
