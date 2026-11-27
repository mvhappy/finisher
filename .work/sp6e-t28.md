# sp6e-t28: 6E Task 28, one-click refresh confirmed by a person (#824, lane l3)

## Goal
media.refresh (dry run, expect, keep for any asset via declined_files, relink refused until item.relink), fin asset refresh, console listing; then item.relink (OD2d) and wire relink.

## Status
- Built and reviewed (server, CLI); review fixes in. Owner (a): declined_files (media 0004) done.
- Gates 57/57 and tests green on the merge with integration at 553a48039's base; integration moved, merged again at 23bb16f86 (clean), not re-verified.

## Next step
On 23bb16f86: regen, rebuild fin-node addons, cargo test -p fin --test cli_asset_refresh --test cli_output_schema, vitest media-refresh*, media-vetted, media-roots, media-render-preflight, gates; then merge into sp4c-edit-breadth with trailer Task: #824 (keep #824 open).
- Fix first (lane a, mail 10934): ASSET_CHANGED's assets[].refreshable (Task 27 refreshableOf) is not a declared detail key in fin-errors; strict errors make it INTERNAL in e2e render step 10. Declare it, add a catalogue test.
- Then item.relink in its own branch: schema 13->14 (bump in its own last commit), inverse, policy checks, goldens incl. fin-wasm fonts.json, skew pin, generated types, WASM budget; review on claudeAgent_claude_oleh; wire action relink.

## Blockers/questions
Maintenance shutdown of olhapi-t3code (orch mail 10908): idle until it ends.

## Last verification
553a48039 merged with integration: gates 57/57; fin cli_asset_refresh+cli_output_schema 12/12 (pre-fmt run 18/18 refresh); vitest media-refresh-rpc 19/19, media-refresh suites 47/47.
