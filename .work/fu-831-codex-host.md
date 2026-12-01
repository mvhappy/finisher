# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874 detection; lands first).

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.

## Next step
- Lead review, then land after home/fu-874-followups (not submitted to the land queue by this lane).

## Blockers/questions
- None.

## Next step (also)
- Merge lane c's final home/fu-874-followups when the lead asks (the f8258d210 merge was aborted: NOT LAND there). At that merge: share the denied-path matcher with their binaryDeniedRefusal; their profile's one-file hole inside ~/.codex then covers the host grant too.

## Last verification
- Lane c review points: fresh fake-codex (heavy, 11:26); vitest host/launch/probe/session/detect/cli-home/seams 193 pass, 1 skip, only the real-binary launcher test fails (needs .cache/codex); tsc clean; gates --fast 32/32.
