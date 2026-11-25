# fu-713-macos-base

## Goal
#713: the macOS base failures of a full finisherd run, each re-checked on the current
sp4c-edit-breadth tip and fixed at its cause.

## Status
- hooks-session size cap: still failed (runtime.ts 597 > 595, runtime-engine.ts 596 > 580).
  The caps are 7F's budget (hooks take call-site lines only), so the files are split, caps kept:
  `sandboxNotices` to runtime-nodes.ts, `branchHead` to read-at.ts, `CapsCache` and
  `instanceGate` to runtime-live.ts. Now 582 and 564.
- strip-types path-worker-thread: no longer reproduces (fixed by #615, 1839ce5ff).
- media-proxy VideoToolbox: not reproduced (issue comments; not changed).
- agent-carve, agent-console, agent-subagents, agent-claude-shell: pass alone and under load
  (fixed by #560, #741, #749, #470). Nothing changed.

## Next step
- Review and merge into sp4c-edit-breadth; close #713 citing the merge.

## Blockers/questions
- None.

## Last verification
- hooks-session + strip-types 2/2 alone and under 12 CPU burners; 17 runtime test files pass.
