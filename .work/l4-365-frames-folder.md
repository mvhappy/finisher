# l4-365-frames-folder

## Goal
#365 owner decision 2026-11-26: withheld projects' looks go to a server-only folder; agent `--out` refused; agents.frames documented as best effort for Claude Code/Codex until the agent sandbox.

## Status
Implemented and tested; awaiting coordinator review and merge into sp4c-edit-breadth.

## Next step
Coordinator review; merge (the merge commit deletes this file).

## Blockers/questions
None.

## Last verification
vitest: media-held-frames, agent-cli-frames, media-look-kind/media-look (look|destination|onSucceeded), agent-frames-setting, agent-claude-session frames_withheld: pass. tsc apps/finisherd: clean. cargo check -p fin: ok. Gates principal-kind, module-escapes, file-size, strip-types, cloud-imports, error-ledger, rust-fmt: pass.
