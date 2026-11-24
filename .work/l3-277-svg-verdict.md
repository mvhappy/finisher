# l3-277-svg-verdict

## Goal
Issue #277: svg-verdict hardening (O_NOCTTY, contract wording, coarse-stamp hash cache, lstat before staging).

## Status
- Item 1 (O_NOCTTY in the ORIGINAL open): done.
- Item 2 (MediaSvgVerdictSuccess ASSET_CHANGED wording): done.
- Item 3 (racy stamp rule in the hash cache): open.
- Item 4 (split svg-check.ts, then lstat before ensure's staging): open.

## Next step
Item 3: trust a cached hash only when the file's newest stamp is older than the stamp granularity at read start.

## Blockers/questions
None.

## Last verification
vitest apps/finisherd/test/svg-verdict.test.ts: 19 passed.
