# fu-228-win-rs

## Goal
Fix three red Windows CI tests (run 46880310612): fin-workers media container SHM_REFUSED,
fin-store dir_cache LeaseLost, fin-node acl_broker revoke DACL compare.

## Status
- All three fixed by reasoning (no Windows host); one commit each.

## Next step
- Confirm on the next Windows CI run; the media container and acl tests only run there.

## Blockers/questions
- None.

## Last verification
- Linux: fin-store dir_cache (also 6/6 under CPU starvation, was 1/3 failing), fin-workers
  a_verbatim_path; clippy -D warnings fin-store fin-workers fin-node fin-sandbox.
- windows-gnu check of fin-node/fin-workers tests blocked by napi and thorvg build scripts.
