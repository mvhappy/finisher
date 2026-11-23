# p3-497-plugin-tmp

## Goal
#497: a retired plugin key's temp that Windows still holds is left for the next sweep, never throwing.

## Status
- keys.ts: the start sweep retries; removeKeyTmp is one attempt that records a leftover;
  keyTmpReady refuses a key whose temp is still held (PLUGIN_RUNTIME_UNAVAILABLE tmpInUse).
- Codex re-review 2: no blockers.

## Next step
- Land; close #497.

## Blockers/questions
- None.

## Last verification
- Windows: plugins-key-tmp and plugin host suites 70 passed, tsc clean.
