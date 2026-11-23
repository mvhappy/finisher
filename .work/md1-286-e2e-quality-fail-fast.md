# md1-286-e2e-quality-fail-fast
Goal: #286, e2e render step 5 fails fast when the quality check job ends without a verdict.
Status: review blockers fixed (requalify names the in-flight job; wait counted from the scenario start); vitest for media-encoder-quality pending.
Next step: run vitest media-encoder-quality.test.ts in the main MD1 checkout, Codex re-check, land.
Blockers/questions: the macOS path (VideoToolbox) runs only on a Mac; Linux runs the unit tests only.
Last verification: node --test scripts/e2e/render-lib.test.mjs (14 pass).
