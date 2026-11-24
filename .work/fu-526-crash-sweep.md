# fu-526-crash-sweep

Goal: #526, crash recovery sweeps the escapees of a sandbox a SIGKILLed finisherd never closed.
Status: review findings applied (unreadable file kept whole, eviction at MAX_MARKERS, close/open-failure tests, host box kept while its markers are, linked host dir not followed, fixed-word errors, residuals in the header); pending owner review.
Next step: owner review; merge after fu-527-macos-sweep (merged in here).
Blockers/questions: the sweep runs in Runtime.boot after recoverAfterCrash, not inside it (recoverAfterCrash is sync; its callers include a sync property test).
Last verification: vitest agent-scope-marker (13 passed; each new test fails with its fix reverted) + agent-marked-sweep + agent-sandbox-seams + agent-runtime + agent-sandbox with TMPDIR=/tmp and --testTimeout=60000: 95 passed, 6 skipped, 1 load flake (marked-sweep "a retry resumes"); at the 5 s default, 9 seams cases time out under load avg ~240, as on the base; tsc; check-file-size; check-commit-messages.
