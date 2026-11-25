# p3-689-windows

Goal: #689 (7G Task 17) Windows rows: fix the Windows failures of the full set, file the rest.
Status: test/gate fixes for Windows (symlink skips, rootKey, materialise verbatim, mf export rule, model-pins posix, e2e workspace path, jobs-rpc #441 warning).
Next step: Windows rerun of the fixed tests and the fin CLI server tests with a fresh test addon, then file issues, record on #689, land.
Blockers/questions: none.
Last verification: Linux: touched vitest files pass (178), check-model-pins ok.
