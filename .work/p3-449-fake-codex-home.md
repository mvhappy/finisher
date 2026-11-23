# p3-449-fake-codex-home

## Goal
#449 group G1: the fake Codex panics on Windows (CODEX_HOME pasted unescaped into JSON).

## Status
- Substituted after parsing; unit test with a backslash home.

## Next step
- Land (reviewed by Codex, no blockers); file the other #449 groups.

## Blockers/questions
- None.

## Last verification
- Linux: the new test fails before the fix, passes after; fin-agent-fakes all ok; clippy clean.
- Windows: fake-Codex suites 57 passed, 3 failed (was 54 failed; the 3 are separator
  assertions, filed with the #449 groups); agent-codex-detect/probe 45 passed, 2 failed (was 31).
