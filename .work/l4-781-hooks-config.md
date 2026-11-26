# l4-781-hooks-config

## Goal
#781: hook dispatch reads a trusted project's hooks file, the files its hooks name and their real paths in the path worker (never on the event loop); late fails closed.

## Status
- project-read.ts (worker reads, snapshot, real paths), event-index.ts (index split from engine.ts), config.ts head/files/resolve(files)/async applies, engine late handling, process.ts async recheck, lateBlockedError, spec §8.6.4 item 14 and §9.1 cost updated.
- New tests: test/hooks-dead-mount.test.ts; hooks-engine cost test adjusted (trusted dispatch is async).

## Next step
- L4 coordinator review, then merge into sp4c-edit-breadth (closes #781).

## Blockers/questions
- none

## Last verification
- tsc -p apps/finisherd clean; gates file-size, module-escapes, strip-types, cloud-imports pass.
- vitest: hooks-dead-mount, hooks-engine, hooks-config 64/64; hooks-review/context/session/chain/process/credential/jobs, plugins-hooks, plugin-hook-kind, media-render-hooks 185 passed, 4 skipped.
- New tests fail on the old src (3/3), pass on the new.
- Not run: Windows, macOS (dead-mount tests are POSIX-only: mkfifo).
