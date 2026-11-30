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
- finisherd typecheck ok; asset-url.test.ts 10/10 with FIN_STRICT_TIMING=1 (28/28 each).
- 10 full apps/finisherd runs: asset-url passed 10/10; other flakes: media-matte-sweep 3x (#986), agent-cowriter rollback per author, plugins-cold cold_job_never_warm, verdict-store miss-read (no issues yet) 1x each.
