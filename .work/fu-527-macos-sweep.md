# fu-527-macos-sweep

Goal: #527, the marked orphan sweep on macOS via a structured environment read (KERN_PROCARGS2 through fin-node).
Status: done, pending review. fin-node `processEnvironment`/`processIds` (src/proc_env.rs), marked-sweep.ts darwin table, sandbox.ts close sweep on macOS.
Next step: owner review; then merge (fu-526-crash-sweep stacks on it).
Blockers/questions: macOS 27 hides platform binaries' environments in KERN_PROCARGS2 (an escapee running /bin/* is missed); owner to accept as residual.
Last verification: cargo test -p fin-node --test proc_env (7 passed); vitest agent-marked-sweep incl. the macOS live case; tsc; clippy -D warnings (--features test-hooks: without it fin-store fails, #649); gates.
