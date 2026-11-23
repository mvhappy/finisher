# l3-376-vpx-aarch64

## Goal
#376: libvpx VP9 decode on Linux aarch64 — real-toolchain config, cross build, qemu tests, gate lifted.

## Status
- Step 1 done: gen-vpx-config.mjs configures with the target's own GCC (CROSS prefix off-arch, no
  stand-in) and checks each target's SIMD; aarch64 config regenerated with aarch64-linux-gnu-gcc:
  byte-identical to the committed one, SHA256SUMS unchanged.

## Next step
- Step 2: cross-build fin-vpx-sys and fin-codecs for aarch64-unknown-linux-gnu.
- Step 3: failing test (VP9 decodes on aarch64 Linux), run vpx/probe tests under qemu.
- Step 4: lift the gate (build.rs, BUILT, fin-codecs cfgs, guidance row), docs/spec/notices.

## Blockers/questions
- None.

## Last verification
- node --test scripts/gen-vpx-config.test.mjs: 9 pass.
