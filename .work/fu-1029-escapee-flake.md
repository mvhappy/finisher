# fu-1029-escapee-flake

Goal: make the agent-scope-marker `escapee()` helper escape its group deterministically (#1029).
Status: fix committed (test only); unverified: vitest repro + strict loop + typecheck pending.
Next step: delayed-setsid repro (old helper fails, new passes, 3x each); file 10x with FIN_STRICT_TIMING=1; finisherd typecheck.
Blockers/questions: none.
Last verification: none under vitest yet (worker1's heavy queue was full; the proofs moved to another host).
