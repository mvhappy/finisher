# fu-643-catalog-fp

Goal: #643, keep the catalog within 1 KiB per file with real fp2 fingerprints (stored as tagged BLOBs).
Status: implemented and verified; review's two test gaps (purge, rename/move with real fp2) covered; not landed.
Next step: review, then land into sp4c-edit-breadth and close #643 citing the merge commit.
Blockers/questions: none.
Last verification (2026-11-25): vitest apps/finisherd/test/library/ 24 files, 213 tests pass;
  catalog-size 995 B/file (was 1036); pnpm --filter finisherd typecheck ok; node scripts/gates.mjs 57/57.
