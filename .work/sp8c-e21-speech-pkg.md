# sp8c-e21-speech-pkg — 8C Task 21 (#684, #799)

## Goal
Bundled `@finisher/speech` package (interim: raw CTC, no language), executables in the bundled
hashes (Decision 18), the test-language hook and its gate, `analysis.run`/`model.fetch` events.

## Status
- Package, two-hash bundled list, bundle/gate scripts, test hook, events: written.
- Built against `home/sp8c-d17b-run` (merged in; re-merge when P3b pushes).
- Fable judge rulings and the deviations: in the plan's Task 21 As-built note.

## Next step
- Run the named checks (heavy lock is contended); fix; Opus review; As-built + tick.
- Land only after `sp8c-d17b-run` (task #814) is on `sp4c-edit-breadth`; re-merge integration first.
- Merge commit body ends `Task: #799` then `Co-Authored-By`; after push: comment SHA on #684,
  `tasks done 799 --commit <sha> --branch sp4c-edit-breadth`.

## Blockers/questions
- Owed by the 17-run lane (#814): `run.ts` calls `analysis/journal.ts` `recordCacheHit` on a cache hit.
- Owed to the contracts lane: `plugin.list` `bundled.executables` (in-process only now).
- Owed to Task 22: CI runs `bundle-native-plugins.mjs` + `check-bundled-native.mjs` on releases.

## Last verification
- `node --test` bundle-native-plugins, check-bundled-native, check-test-hooks: pass.
- `check-model-pins.mjs`, `check-test-hooks.mjs`: pass.
