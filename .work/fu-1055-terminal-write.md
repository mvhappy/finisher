# fu-1055-terminal-write

Goal: #1055 — a throwing terminal write after onSucceeded must not end the job `failed`.

Status: scope cut to the terminal-write retry (hooks.ts retryTerminalWrite, engine.end, runDispatched guard). Gem's dispatch retry, recount, announce catch and holds change dropped. The retry runs until the write lands; only a close or crash leaves the row in phase: hooks (replay as after a stop mid-hook).

Next step: hooks.test.ts + finisherd tsc green under heavy; merge origin/sp4c-edit-breadth; jobs folder + pnpm gates under heavy.

Blockers/questions: none.

Last verification: not yet run on this commit.
