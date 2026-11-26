# l4-365-frames-folder

## Goal
#365 owner decision 2026-11-26: withheld projects' looks go to a server-only folder; agent `--out` refused; agents.frames documented as best effort for Claude Code/Codex until the agent sandbox.

## Status
Opus review (S1-S3, N1-N6) and Sonnet re-check (dedupe mark, pathless held errors, 0700 tighten) fixed; awaiting merge into sp4c-edit-breadth.

## Next step
Coordinator review; merge (the merge commit deletes this file).

## Blockers/questions
None.

## Last verification
vitest: media-held-frames (17), media-look-kind, media-look (61 with held-frames); jobs-rpc, media-coalesce, media-probe-deep with the test-hooks binary: pass. tsc apps/finisherd clean. Gates principal-kind, module-escapes, file-size, strip-types, error-ledger: pass.
