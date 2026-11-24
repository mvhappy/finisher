# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's output shapes,
items 1, 3, 4, 5, 7, 18–31, plus the output conventions as a check (timestamps ms, one
warning shape, string tag on every union, one type per key, `session` for session ids).

## Status
- Committed: the conventions check (scripts/output-conventions.mjs, wired into
  check-registry.mjs; contracts test over relayed RPC results), baseline exceptions.
- Uncommitted, untested (disk under 25 GB stopped the build): items 3, 4, 7, 21, 22, 23 (pause/resume
  `{jobs, dispatch}` at source), 26, 27, 28, 30, union tags (`kind`) on writes, reprobe, log, help,
  guide (at source), look, listen, render, project create, try drop, fonts ls; UnixMs and
  Warning types; approvals `session`; project open `resolved` one object.

## Next step
- Free disk, build natives + fin, run fin tests, fix fallout, commit per item.
- Then: 18, 19, 20, 24, 25, 29 (warnings), 1 (schema Dynamic), skill texts, spec, regen.

## Blockers/questions
- Off limits: files of d51-t3-typed-errors (rollback.ts, media/{render,look,listen,thumbs,pcm,proxy}.ts, …).
- One type per key over all outputs: ~60 keys conflict beyond the items (owner).
- job cancel of an ended job: an error code needs fin-errors (Task 3 files).

## Last verification
- node --test scripts/output-conventions.test.mjs scripts/check-registry.test.mjs: pass.
