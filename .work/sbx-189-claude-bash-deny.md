# sbx-189-claude-bash-deny

## Goal
#189 review fixes (coordinator, 2026-11-28): B1 firmlink spellings, S1 hole read in the proof,
S2 ignored glob patterns, S3 unescaped holes refused, S4 no silent missing guard + canary required,
nits (fake matcher case, probe.ts JSDoc).

## Status
- fix-845 merged (22a1a9399).

## Next step
- B1, S1, S2, S3+S4, nits; then suites, e2e claude, gates.

## Blockers/questions
- none

## Last verification
- pre-review head 6f473c19e: suites, e2e claude manual+auto, gates 59/59
