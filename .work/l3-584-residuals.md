# l3-584-residuals

## Goal
Finish #584's open residuals (svg-fonts review): otherFaces for an unpinned check face,
font memo stamp/eviction/lock, warm-hit tests, faceless raster cache, kurbo hidden API,
review nits (in-flight key by font paths, back-off expiry test, svg_text_bound cases).

## Status
- All items implemented and committed locally (not pushed).

## Next step
- Review, then merge into sp4c-edit-breadth; close #584 citing the merge commit.

## Blockers/questions
- fonts.rs non-Unix branch (file id via the no-follow opener) compiles only by a cfg-flipped
  run on Linux; a Windows build/test is still to run.
- Unrelated flake seen: fin-library tests/watch_linux.rs watches_directories_and_skips_dot_directories (1 of 4 runs).

## Last verification
- cargo test -p fin-workers --test media_svgs --test media_svg_check; --bins fonts/svgs: ok
- cargo test -p fin-graphics: ok; cargo test -p fin-library: ok (flake above aside)
- cargo clippy -p fin-workers -p fin-graphics -p fin-library --all-targets -D warnings: ok; cargo fmt --check: ok
- vitest media-svg-faces, media-svg-check, svg-verdict, media-look-kind: 109 passed
- finisherd typecheck, check-file-size, gates (54): ok
