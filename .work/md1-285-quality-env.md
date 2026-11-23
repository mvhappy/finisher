# md1-285-quality-env

## Goal
#285 (#391, #392, #393): key encoder-quality verdicts by a worker-side `envId` digest (encoder
adapter's full UMD driver version + OS build with UBR); the worker backstop recomputes it.

## Status
- Implemented and verified on Linux (fin-media, fin-codecs `quality_env`, fin-workers
  backstop, finisherd key/format 2/requalify re-probe, regenerated types). Not merged.

## Next step
- Owner: sp6 spec line 335 (6E Tasks 30–32 as built) still says "keyed by encoder, adapter,
  driver, OS build"; not edited (home/md1-226 changes that spec file).
- Owner: fin-codecs lib.rs unsafe list should name `quality_env.rs` (Windows `win` module);
  not edited (L3 owns lib.rs, home/sp6b2-w).
- Full UMD version is read in `quality_env` by LUID, not added to `AdapterBinding`/`d3d.rs`
  (home/sp6b2-w changes mf/sys/d3d.rs).

## Blockers/questions
- Windows registry/DXGI/mfplat reads are type- and clippy-checked against windows 0.62.2
  for x86_64-pc-windows-gnu in a scratch crate only; never run on Windows; the
  cfg(windows) path of fin-codecs itself is not compiled here.

## Last verification
- cargo test -p fin-codecs 259/0, -p fin-media 241/0, -p fin-workers --no-fail-fast 520/0;
  fin-node --no-run ok; clippy -D warnings fin-codecs/fin-media ok, fin-workers only #512.
- vitest media-encoder-quality 21/21, media-look 13/13; tsc ok; check-generated-types ok;
  gates ok; pnpm e2e render PASS (lavapipe).
