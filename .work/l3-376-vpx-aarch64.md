# l3-376-vpx-aarch64

## Goal
#376: libvpx VP9 decode on Linux aarch64 — real-toolchain config, cross build, qemu tests, gate lifted.

## Status
- Done: gen-vpx-config uses the target's own GCC (config byte-identical, SUMS unchanged);
  gate lifted in fin-vpx-sys/fin-codecs, vp9PluginLinux row dropped; docs, notices, spec, plan.

## Next step
- Merge into sp4c-edit-breadth; then close #376 citing the merge commit.
- #520 (6B-2 as-built section in the media spec): its aarch64-gate item is moot now.

## Blockers/questions
- No native aarch64 Linux host has run the tests (qemu-user only).
- probe's hung_platform_decoder_dropped_in_time overruns its 16 s bound under qemu when the
  suite runs in parallel on a loaded host (passes alone and serial).

## Last verification
- aarch64 (qemu): fin-vpx-sys 8+2, fin-codecs lib 42, vpx 15, probe 15 (--test-threads=1).
- x86_64: cargo test -p fin-vpx-sys -p fin-codecs green; clippy -D warnings clean on both targets.
- node --test gen-vpx-config + check-crate-deps: 52 pass.
