# fu-984-asset-url-flake

## Goal
Fix the flaky `asset_url_copies_merged_and_limited` (apps/finisherd/test/asset-url.test.ts, #984).

## Status
- Cause: the three requests' snapshots answer in any order on a loaded host; when the SVG's beats both PNGs', it takes the one slot and opens logo.svg before the check.
- Fix: `AssetUrls.pending()` (requests waiting on a copy); the test asks for the SVG once both PNG requests wait on the held copy, then waits until the SVG's request waits too.

## Next step
- Lane c: land-check and submit.

## Blockers/questions
- None.

## Last verification
- See the commit message.
