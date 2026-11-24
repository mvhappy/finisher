# fu-527-macos-sweep

Goal: #527, the marked orphan sweep on macOS via a structured environment read (KERN_PROCARGS2 through fin-node).
Status: fin-node `processEnvironment`/`processIds` (src/proc_env.rs), marked-sweep.ts darwin table, sandbox.ts close sweep on macOS.
Next step: run the macOS vitest (agent-marked-sweep.test.ts) once the fin-node test build is in; clippy -D warnings on fin-node.
Blockers/questions: macOS 27 hides platform binaries' environments in KERN_PROCARGS2 (an escapee running /bin/* is missed); owner to accept as residual.
Last verification: cargo test -p fin-node --test proc_env (7 passed); finisherd tsc; check-file-size, check-rust-fmt, check-strip-types.
