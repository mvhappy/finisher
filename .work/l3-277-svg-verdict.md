# l3-277-svg-verdict

## Goal
Issue #277: svg-verdict hardening (O_NOCTTY, contract wording, coarse-stamp hash cache, lstat before staging).

## Status
All four items done; awaiting review and merge into sp4c-edit-breadth.

## Next step
Review, then merge; close #277 citing the merge commit.

## Blockers/questions
- Residual (documented in svg-verdict.ts): a network FS whose clock runs behind the host's by about 2 s can still keep a racy hash.
- Residual: ensure without a BLAKE3 (looks) still stages through fin-probe's open (follows links); out of #277's scope.

## Last verification
vitest svg-verdict, media-svg-check, media-svg-faces, template-check(-deadline), asset-probe, asset-place: 7 files, 139 passed.
finisherd typecheck: clean. check-file-size: ok. gates: 53 passed.
