# md1-286-e2e-quality-fail-fast
Goal: #286, e2e render step 5 fails fast when the quality check job ends without a verdict.
Status: implemented; render-lib tests pass.
Next step: Codex review, then land into sp4c-edit-breadth.
Blockers/questions: the macOS path (VideoToolbox) runs only on a Mac; Linux runs the unit tests only.
Last verification: node --test scripts/e2e/render-lib.test.mjs (14 pass).
