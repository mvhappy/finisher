# l4-365-frames-folder

## Goal
#365 owner decision 2026-11-26: withheld projects' looks go to a server-only folder; agent `--out` refused; agents.frames documented as best effort for Claude Code/Codex until the agent sandbox.

## Status
Opus review (S1-S3, N1-N6) fixed; awaiting coordinator re-check and merge into sp4c-edit-breadth.

## Next step
Coordinator review; merge (the merge commit deletes this file).

## Blockers/questions
None.

## Last verification
vitest: media-held-frames, agent-cli-frames, agent-frames-setting, media-look-kind, media-look (92 pass); jobs-rpc + agent-claude-session with the test-hooks binary and fin built (77 pass). tsc apps/finisherd clean. Gates principal-kind, module-escapes, file-size, strip-types, cloud-imports, error-ledger: pass.
