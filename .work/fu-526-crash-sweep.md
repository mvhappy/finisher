# fu-526-crash-sweep

Goal: #526, crash recovery sweeps the escapees of a sandbox a SIGKILLed finisherd never closed.
Status: done, pending review. agent/scope-marker.ts (agents/<id>/sandbox.scope, {v:1,markers}), recorded before the first unlaunched process, dropped at a close whose sweep finished; runtime.boot sweeps every dir's markers right after recoverAfterCrash; sweepHostSandboxes sweeps host-* markers before removing the dir.
Next step: owner review; merge after fu-527-macos-sweep.
Blockers/questions: the sweep runs in Runtime.boot after recoverAfterCrash, not inside it (recoverAfterCrash is sync; its callers include a sync property test).
Last verification: vitest agent-scope-marker + agent-marked-sweep (22 passed, Linux live case skipped on macOS); agent-sandbox-seams/runtime/sandbox targeted (21 passed); tsc; gates.
