# l4-781-hooks-config

## Goal
#781: hook dispatch reads a trusted project's hooks file, the files its hooks name and their real paths in the path worker (never on the event loop); late fails closed.

## Status
- project-read.ts (worker reads, snapshot, real paths), event-index.ts (index split from engine.ts), config.ts head/files/resolve(files)/async applies, engine late handling, process.ts async recheck, lateBlockedError, spec §8.6.4 item 14 and §9.1 cost updated.
- New tests: test/hooks-dead-mount.test.ts; hooks-engine cost test adjusted (trusted dispatch is async).

## Next step
- Run hooks-* and plugins-hooks tests; push; report to the L4 coordinator.

## Blockers/questions
- none

## Last verification
- tsc -p apps/finisherd: clean.
