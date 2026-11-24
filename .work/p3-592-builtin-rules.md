# p3-592-builtin-rules

## Goal
#592 items 1-4 (Windows stream names, withdraw on every expiry, test assertion, platform-true
card names and the remembered round trip). Item 5 waits for the owner (asked on #592).

## Status
- Done; review (Opus 5.5, claude-m): no blockers, optional 1-3 applied.

## Next step
- Land; leave #592 open for item 5.

## Blockers/questions
- Item 5 (owner): refuse project/projectLocal remember of a workspace card (recommended).

## Last verification
- Linux: agent-* suites 3176 passed; 5 failures, 4 also failing on integration
  (#614, #615) and one flaky alone-pass (codex differential); gates 54/54.
- Windows 11: agent-builtin-rules, agent-tools, agent-permissions 64 passed, 20 skipped.
