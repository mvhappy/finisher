# fu-256-seccomp

## Goal
Issue #256: the held-back seccomp spec/comment edits (item 1, with #240's §7.3 AM-Q6 paragraph)
and full Claude Code / Codex sessions under the `agent` filter (item 3). Item 2 is the owner's.

## Status
- Item 1 done (spec 7 rev 16, comments, regen). Item 3: Claude session passes; evidence in §25.4.

## Next step
- Final verification (fin-errors tests, clippy, regen fixpoint, finisherd typecheck, gates).

## Blockers/questions
- Codex is not signed in on this host: its session test skips; a full Codex session is owed (§25.5).

## Last verification
- `cargo test -p fin-sandbox --features test-hooks`: all pass (linux_seccomp 14 + 2 ignored).
- `--ignored a_claude_code_session`: pass (Claude Code 2.1.327, haiku).
