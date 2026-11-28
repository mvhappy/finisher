# fu-849-tip-rest

## Goal
Fix the remaining integration failures of #849 (land check), test-first.

## Status
- Fixed: fin-plugin-sdk public_api, fin-jobs envelope (ShapeKind2), fin-workers host_common (fin-analyze), read-cursors schemaVersion, fin-fix-strings.
- Already passing on this base: fin-registry search_requires, eval tag/check/drive (4f4bf044a).

## Next step
- Owner: review, merge into sp4c-edit-breadth; close #849 after the land check passes on the merge.

## Blockers/questions
- None.

## Last verification
- Named Rust tests and vitest files pass; clippy, fmt, regen, gates: see the branch's report.
