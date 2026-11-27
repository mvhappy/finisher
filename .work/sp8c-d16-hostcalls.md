# sp8c-d16-hostcalls
Goal: 8C Task 16 (#684): host calls media.pcm, analysis.get|find, job.submit.
Status: implemented; TS side not yet run (plugins-calls-analysis.test.ts unverified).
Next step: run vitest plugins-calls-analysis plugins-calls plugins-diagnostics plugins-lifecycle plugins-bundled plugins-cold analysis-kind; fix; clippy workspace; gates; tick the plan's Task 16 box.
Blockers/questions: none.
Last verification: cargo test fin-shm, fin-media pcm_read, fin-node pcm_copy, fin-workers audio_src, fin-plugin-api/-test/fin-errors pass; clippy fin-shm/media/workers/node clean; finisherd tsc clean.
