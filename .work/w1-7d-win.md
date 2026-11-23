# w1-7d-win

Goal: Windows 11 rows for #486 and #487 (7D test stubs).

Status: fixes in; Windows targeted runs pass.

Next step: Linux targeted tests, clippy, gates; Codex review; land into sp4c-edit-breadth.

Blockers/questions:
- #485 left: its fix is in path-rules.ts, which AG1's open branch ag1-479-patch-home changes.

Last verification: Windows: fin-agent-fakes fake_claude_auto, fake_claude_bash_transcript; vitest agent-claude-detect, agent-claude-account, eval harness/claude-code pass.
