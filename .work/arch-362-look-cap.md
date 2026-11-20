# arch-362-look-cap

## Goal
#362: default `fin look` frame capped at 1,266,000 px (16:9 → 1500x844) as well as 2000 px;
opaque PNGs (looks, thumbs, sprites) written as RGB. Plan: arch-vision.md Task #362.

## Status
- Design decided (Fable); code, tests, specs done; Codex reviews 1+2 fixed (e2e pins, help, sweep, thumbs/strip recipe v2).

## Next step
- Full set done (see below); rerun of affected tests after integration merge, then land.


## Blockers/questions
- None. No overlap with sp7g-* branches.

## Last verification
- Full set 2026-11-20: gates, e2e pass (GPU scenarios skip: no Vulkan here); clippy clean after as_chunks; flaky-only failures pass alone (family_test fails only under flock: inherited fd 3).
