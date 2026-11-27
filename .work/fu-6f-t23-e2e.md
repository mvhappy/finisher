# fu-6f-t23-e2e: 6F Task 23, the e2e `preview` scenario and its CI job

## Goal
`scripts/e2e/{preview.mjs, preview-lib.mjs, preview-lib.test.mjs}` (scenario discovered via `SCENARIO`), plus a new Linux workflow `.github/workflows/preview.yml` (Playwright Chromium at the pinned revision, actions pinned to SHAs). Plan: 6F Task 23.

## Status
Branch created; reading done; cold builds starting.

## Next step
Write failing tests (`preview_lib_frame_ids_match_look`, `dist_loads_without_node_modules`), then implement.

## Blockers/questions
None.

## Last verification
None yet.
