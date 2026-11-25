# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Verification complete; sp4c-edit-breadth merged in twice (latest 2026-11-25), no findings,
  allow-list empty. Not merged into sp4c-edit-breadth (coordinator merges).

## Next step
- Review; merge into sp4c-edit-breadth; close #571.

## Blockers/questions
- None. Remaining test failures are base ones: #560 (agent-console --kind, 2), #713
  (hooks-session size cap, strip-types), #700 (fin-node history, 2), #701 (render-prepare),
  #644 (library/stages), #737 (agent-sandbox-seams, media-look on Landlock, agent-carve race),
  fin-store scan non_utf8_names_are_foreign on /dev/shm (environment).

## Last verification
- clippy -D warnings: fin, fin-store, plugin-api, core, registry, fonts, errors, jobs, journal,
  media, workers (fin-store/test-hooks); fin-node (test-hooks): clean.
- cargo test: fin 816/816 (FIN_REQUIRE_SERVER=1); fin-core, fin-store (1 env), plugin-api,
  registry, fonts, jobs, journal, errors, media, workers, fin-node: pass.
- finisherd, preview and fin-node vitest, all 430 files in batches: only the base failures above.
- tsc contracts, finisherd, preview, fin-node: clean; contracts vitest 188/188.
- check-registry, output-conventions tests, regen no diff, gates 56/56.
