# arch-362-look-cap

## Goal
#362: default `fin look` frame capped at 1,266,000 px (16:9 → 1500x844) as well as 2000 px;
opaque PNGs (looks, thumbs, sprites) written as RGB. Plan: arch-vision.md Task #362.

## Status
- PAUSED by owner order (2026-11-21 ~01:50 CET): no new runs, no landing until resumed.
- Design decided (Fable); code, tests, specs done; Codex reviews 1-3 fixed (e2e pins, help,
  sweep, thumbs/strip recipe v2, rustfmt, as_chunks). No open review findings.
- Integration merged at d6a091c1a (after the last full set).

## Next step
- On resume: rerun the merge-affected tests (fin-media, fin-workers png_out/media_look/
  media_thumbs, fin look::/images::, finisherd media-thumbs + agent-builtin-images, e2e lib
  tests), then land per the brief (merge commit, close #362, delete branch, clean target dir).

## Blockers/questions
- Heavy-lock queue is long: two runs hit the 2 h background limit while waiting.
- No Vulkan driver on this host: GPU render checks (worker look/thumb colour type, online look,
  e2e look) skip here; png_out unit tests cover the encoder directly.

## Last verification
- Full set before the last integration merge: gates pass, e2e pass (GPU scenarios skip),
  clippy clean after as_chunks, cargo fmt clean; failures were load/stale only and pass alone
  (cli_note after fin-node rebuild, watch_linux, svg-check, plugins-registries, engine.test;
  family_test fails only under flock: the lock's inherited fd 3).
