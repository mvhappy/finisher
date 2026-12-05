# sp9-t26-project-list

## Goal
Sub-project 9, Task 26 (#1148): `project.list` carries a poster and a duration for each project.

## Status
Reviewed (no Critical or Important finding open), `sp4c-edit-breadth` merged in, ready to land.

## Next step
Land through the queue.

## Blockers/questions
- Windows untested: `project-list.test.ts` spawns the server there, so three rows end the quiet period on real timers (2 s, under `until`).
- Windows untested: the two clock-driven server rows run an in-process server, which the file otherwise avoids on Windows.
- Windows untested: `project-poster.test.ts` removes its temp folder of real engines in `afterEach`; late handle closes (#710) are met only by `rmSync`'s retries.
- Windows untested: the unref'd `setTimeout` of `systemTimers`, and `project.close` while a job is queued.

## Last verification
macOS, after the merge: the poster and list tests, their neighbour files, the contracts tests, typecheck and `node scripts/gates.mjs --fast` pass.
