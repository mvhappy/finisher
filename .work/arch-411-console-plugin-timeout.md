# arch-411-console-plugin-timeout
Goal: #411, console-plugin non_tty_mutations… hits its 90 s timeout under load: diagnose which step waits first.
Status: fixed (two children at once, every command in process); design review done.
Next step: loop under 10 burners (20 runs), full set, Codex review, land; follow-up issues (lazy server import in main.ts; console.test spawnedAll).
Blockers/questions: none.
Last verification: timing laps per step (a local-only instrumentation of the test, not committed); idle 1 run, loaded 20 runs.
