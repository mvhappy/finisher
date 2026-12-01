# fix-1033-media-proxy-flake

## Goal
#1033: media-proxy "with diagnostics off the proxy's job.done has no media object" fails beside
other tests on the Linux land runner, passes alone. Fix by cause, prove with loaded runs.

## Status
- Cause: finisherd's test workers ran at the product's ENCODER_HUNG deadline (4 s per proxy encoder
  call); FIN_TEST_HANG_SCALE (#982) reached only the Rust tests' workers. Fix committed.

## Next step
- Review, then land; close #1033 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- See the commit and the report: media-hang-scale red without the fix, green with it; 10 loaded rounds.
