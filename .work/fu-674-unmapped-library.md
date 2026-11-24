# fu-674-unmapped-library

Goal: #674 — a library-file job on an unmapped library fails its item `FILE_NOT_FOUND {library, reason: unmapped, fix}`; the stage row is `failed` (spends an attempt), not rescanned, and starts its attempts over once the library is back online (owner decision 2026-11-24).

Status: done on the branch; handed back for review and merge into sp4c-edit-breadth (not merged here). Reset op `stagesRetryUnmapped`, called from `goOnline`.

Next step: review; merge into sp4c-edit-breadth; close #674 citing the merge commit. #692 (sub-project 9's map-a-library calls the same reset) stays open.

Blockers/questions: none.

Last verification (2026-11-24): vitest catalog, stages, stage-outcome, service, service-review (69/69); fin-workers media_proxy, media_pcm, bins media::bound; clippy -D warnings fin-workers/fin-library; fmt; finisherd typecheck; file-size, error-ledger, generated-types gates.
