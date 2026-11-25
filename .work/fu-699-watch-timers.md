# fu-699-watch-timers

## Goal
#699: the workspace-watch trigger tests (root_removed_rearms, no_workspace_at_start,
link_hints_ignored) pass on macOS without weakening what they check.

## Status
- Root cause: FSEvents (Node's recursive `fs.watch` on macOS) reports writes made just before
  the watcher armed, 10 to 100 ms after it arms. Those hints arm the quiet (2000) and max-wait
  (4000) timers. No poll timer is left armed (WATCH_POLL_MS is 10000; it never appeared).
- The watcher leaks no timer: a late hint is one extra, harmless refresh.
- Fix (test only): `passArmingHint` on macOS makes a link in `workspace/` after arming and waits
  until the real watcher (`heardWatch`, wrapping the exported `nodeWatch`) reports it. FSEvents
  delivers in order, so every earlier event has come; the burst they armed is let through.

## Next step
- Review and merge into sp4c-edit-breadth; close #699 citing the merge.

## Blockers/questions
- Linux and Windows not run here (their paths are unchanged).

## Last verification
- workspace-watch.test.ts: before 3/3 runs failed; after 4/4 alone and 3/3 under 12 CPU burners.
