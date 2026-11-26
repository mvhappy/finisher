# fu-157-model-pins
Goal: pin the three published speech models in resources/plugins/staged/speech/models.lock.json (#157, UPLOAD.md §4).
Status: lock rows and cards filled; check-model-pins passes; tests pass.
Next step: review (Opus 5.5 subagent), pnpm gates, land into sp4c-edit-breadth.
Blockers/questions: check-model-age passes only from 2026-12-03 16:05 CET (published commits' age); ORT_AGE fails because github.com/microsoft/onnxruntime returns 404 (external, issue to file).
Last verification: node scripts/check-model-pins.mjs OK; node --test check-model-pins/age tests 35/35.
