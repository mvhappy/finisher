# fu-106-svt-out-dir

Goal: #106: SVT-AV1 builds entirely under OUT_DIR (a read-only submodule builds); timings.
Status: built; M4 timings recorded in spec 6 §25.4 (machine not idle).
Next step: review and merge; #106 stays open for the owed timings (idle M4, aarch64 Windows,
x86_64 Linux), listed in spec 6 §25.4.
Blockers/questions: none.
Last verification: read-only build of fin-svt-sys, submodule status (with --ignored) empty; pnpm gates (57 passed).
