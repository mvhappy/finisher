# arch-411-console-plugin-timeout
Goal: #411, console-plugin non_tty_mutations… hits its 90 s timeout under load: diagnose which step waits first.
Status: diagnosed, not fixed; paused by owner order (2026-11-21 11:50 CET).
- Idle (load ~3): 17.6 s total: server start 1.3 s, then 14 console children spawned one after another (`node src/main.ts <cmd>`), ~1.15 s each; the in-process runs ~0 s.
- Loaded (10 un-niced CPU burners, test at nice 10, load ~11): 20/20 time out. Server start 18-24 s first, then 10-22 s per child; only 2-3 of the 8 mutating children finish in 90 s.
- Cause: each child imports the whole server through `src/main.ts` (static imports of every module); the test's cost is 14 child starts in series.
Next step: plan Task 6 design points to Fable: (a) console commands load the server modules lazily in `main.ts` (faster console start in production too), (b) the test spawns one child per gate class and checks the rest in process, (c) spawn the children in parallel, (d) a larger timeout under the repo's FIN_STRICT_TIMING convention. Then fix test-first, loop under load, full set, review, land.
Blockers/questions: none.
Last verification: timing laps per step (a local-only instrumentation of the test, not committed); idle 1 run, loaded 20 runs.
