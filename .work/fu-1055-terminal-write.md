# fu-1055-terminal-write

Goal: #1055 — a throwing terminal write after onSucceeded must not end the job `failed`.

Status: terminal-write retry until it lands; close/crash leave phase: hooks for the restart rerun. Codex review of 7ebfc1324 fixed: retry pump contained, close survives a row-read fault, retry/reminder schedule asserted on the injected clock.

Next step: hooks.test.ts + jobs folder green (heavy, --maxWorkers=3); L3 lands #1055 alone (orch 22:22); gem's fu-1055-rerun-safe-hooks lands separately, not merged here.

Blockers/questions: none.

Last verification: b4dbcbfeb — finisherd tsc 0; hooks.test.ts 18/18; jobs folder 35 files, 381 passed, 2 skipped (heavy, --maxWorkers=3). pnpm gates not yet run.
