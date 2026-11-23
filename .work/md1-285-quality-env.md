# md1-285-quality-env

## Goal
#285 (#391, #392, #393): key encoder-quality verdicts by a worker-side `envId` digest (encoder
adapter's full UMD driver version + OS build with UBR); the worker backstop recomputes it.

## Status
- Implemented; review round 1 fixed (live envId per answer via `caps::kept_live`; unbound
  Windows encoder has no env; FFI in mf/sys/os.rs; mfplat by system directory; spec 335).
- Awaiting MD1's re-review; not merged.

## Next step
- After the re-review: merge into sp4c-edit-breadth (issues #285, #391–#393 close on merge).

## Blockers/questions
- Windows registry/DXGI/mfplat reads are type- and clippy-checked against windows 0.62.2
  for x86_64-pc-windows-gnu in a scratch crate only; never run on Windows; fin-codecs'
  cfg(windows) paths and the cfg(windows) test are not compiled here.

## Last verification
- cargo test -p fin-codecs -p fin-media -p fin-workers --no-fail-fast: 1067/0; fmt ok;
  clippy -D warnings fin-codecs/fin-media ok, fin-workers only #512; fin-node --no-run ok.
- vitest media-encoder-quality 21/21; media-look 11/13 (the 2 expect sandbox "none", but
  integration's #424 made the Linux worker profile ready: "landlock"; not this branch's);
  tsc ok; check-generated-types ok; gates ok; pnpm e2e render PASS (lavapipe).
