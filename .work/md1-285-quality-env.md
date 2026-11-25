# md1-285-quality-env

## Goal
#285 (#391, #392, #393): key encoder-quality verdicts by a worker-side `envId` digest (encoder
adapter's full UMD driver version + OS build with UBR); the worker backstop recomputes it.

## Status
- Implemented; review round 1 fixed; merged with sp4c-edit-breadth (2,020 commits; one test
  conflict: media-look keeps integration's `workerSandbox(s)` and this branch's `qualityCheck: 3`).
- Awaiting MD1's re-review and a Windows run; not merged.

## Next step
- After the re-review and Windows run: merge into sp4c-edit-breadth (#285, #391–#393 close on merge).

## Blockers/questions
- Windows registry/DXGI/mfplat reads are type- and clippy-checked against windows 0.62.2
  for x86_64-pc-windows-gnu in a scratch crate only; never run on Windows; fin-codecs'
  cfg(windows) paths and the cfg(windows) test are not compiled here.

## Last verification
- Linux, after the merge: cargo test -p fin-codecs -p fin-media -p fin-workers --no-fail-fast:
  1142/0; cargo fmt --check ok; clippy -D warnings fin-codecs/fin-media ok.
- finisherd typecheck ok; vitest media-encoder-quality + media-look 34/34; gates 57/57;
  pnpm e2e render PASS (lavapipe).
