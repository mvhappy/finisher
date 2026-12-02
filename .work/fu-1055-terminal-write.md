# fu-1055-terminal-write

Goal: #1055 — a throwing terminal write after onSucceeded must not end the job `failed`.

Status: terminal-write retry until it lands (hooks.ts retryTerminalWrite, engine.end); close/crash leave phase: hooks for the restart rerun. Opus review of 76a0d184f fixed: close test reads row via a fresh store; runDispatched guard dropped (integration's INTERNAL for pre-hook throws, tested); reminder log once a minute.

Next step: tsc + hooks.test.ts + jobs folder green (heavy, --maxWorkers=3); lane L3 merges gem's fu-1055-rerun-safe-hooks (media.frames/look rerun safety: not touched here); then final pnpm gates on pc-worker.

Blockers/questions: none.

Last verification: b4dbcbfeb — finisherd tsc 0; hooks.test.ts 18/18; jobs folder 35 files, 381 passed, 2 skipped (heavy, --maxWorkers=3). pnpm gates not yet run.
