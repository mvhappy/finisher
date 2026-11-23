# p3-449-fake-codex-home

## Goal
#449 group G1: the fake Codex panics on Windows (CODEX_HOME pasted unescaped into JSON).

## Status
- Substituted after parsing; unit test with a backslash home.

## Next step
- Windows fake_codex* run; review; land.

## Blockers/questions
- None.

## Last verification
- Linux: the new test fails before the fix, passes after; fin-agent-fakes all ok; clippy clean.
