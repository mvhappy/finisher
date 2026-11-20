# Upstream of the trimmed `cros-codecs` copy

Finisher's copy of `cros-codecs` holds the **VP9 and AV1 bitstream parsers** and the bit readers
they use, and nothing else (6B-2 plan, OD1, OD2, OD10: no H.264 or HEVC code anywhere in the
source, the binaries or Finisher's own code). Finisher writes its own stateless decoders over
these parsers; it uses none of upstream's decoders or backends.

| | |
|---|---|
| Crate | `cros-codecs` 0.0.6 (crates.io, published 2025-06-18 21:18 CEST; the newest version, read 2026-11-18 CET) |
| Tarball SHA-256 | `80f7441b4f31c17b6b6b7f57f6c202944aad11d0ab23739a9ff88d8d34dec621` (`https://crates.io/api/v1/crates/cros-codecs/0.0.6/download`) |
| Upstream repository | `https://github.com/chromeos/cros-codecs`, commit `7a4211c57ac2e791412f40df2c22fd2cf81104f6` (from the crate's `.cargo_vcs_info.json`) |
| Licence | BSD-3-Clause: the tarball's `LICENSE` ("Copyright 2022 The ChromiumOS Authors", three clauses) and `Cargo.toml`'s `license = "BSD-3-Clause"`, both read 2026-11-18 before vendoring. `LICENSE` is kept here; `THIRD_PARTY_NOTICES.md` carries the text and "trimmed copy: VP9 and AV1 parsers only" |
| Wired in as | `cros-codecs = { version = "=0.0.6", default-features = false }` in the workspace `Cargo.toml` and `[patch.crates-io] cros-codecs = { path = "third_party/cros-codecs" }`; `fin-codecs` depends on it |
| Size | 6,339 lines of Rust in 10 files (`wc -l` over every `.rs` file of the copy, Finisher's own 14-line `src/lib.rs` included; upstream: 47,602 lines in 111 files); the two `parser.rs` files are 5,235 of them (VP9 1,187, AV1 4,048) |

## Kept (from the tarball)

`LICENSE`, `rustfmt.toml`, `src/bitstream_utils.rs`, `src/codec.rs`, `src/codec/vp9.rs`,
`src/codec/vp9/{lookups,parser}.rs`, `src/codec/av1.rs`, `src/codec/av1/{helpers,parser,reader}.rs`;
`src/lib.rs` and `Cargo.toml` are written fresh. Edits: `PATCHES.md` ("Scripted edits").

## Deleted, and why

- `src/codec/{h264,h265}/` and `src/codec/vp8/`, with their test data: H.264 and HEVC are
  royalty-bearing (OD1), VP8 is not served by Finisher's stateless path.
- `src/codec/av1/{synthesizer,writer}.rs`: they write AV1 headers for upstream's encoder.
- `src/decoder/`, `src/backend/`, `src/c2_wrapper/`, `src/device/`, `src/encoder/`,
  `src/image_processing.rs`, `src/utils.rs`, `src/video_frame/`, `src/test_data/`, `lib.rs`'s frame helpers:
  the stateless decoders (behind `backend`: Unix-only `nix`, `libgbm`), the VA-API backend
  (`cros-libva`, which links libva), V4L2, the encoders and Android's C2 wrapper. Linux hardware
  decode is issue #18 and is built on Finisher's own state machines (6B-2 plan Decision 1).
- `examples/`, `test/`, `ci/`, the `Cargo.lock`, Android and ChromiumOS metadata files.
- Every `#[cfg(test)]` block (upstream test streams of unclear provenance, plan Decision 18).
- All Cargo features (`backend`, `v4l2`, `vaapi`) and the optional dependencies behind them
  (`anyhow`, `byteorder`, `crc32fast`, `drm`, `drm-fourcc`, `gbm`, `gbm-sys`, `cros-libva`,
  `nix`, `thiserror`, `v4l2r`, `zerocopy`).
- `log`'s `release_max_level_debug` feature: upstream sets it, and Cargo unifies features over
  the whole workspace, so it capped `log`'s release-build level for every Finisher crate. The copy
  asks for `log = "0.4"` with no features: the level is Finisher's own.

## Reproduce and track

- Reproduce: `node scripts/trim-cros-codecs.mjs` (downloads the tarball into `archive/`, verifies
  the SHA-256, writes this directory and `MANIFEST`); `--verify` compares the script's output with
  `MANIFEST` without writing.
- Gate: `scripts/check-cros-codecs-trim.mjs` (in `pnpm gates`, no network) compares the tree with
  `MANIFEST` and refuses any path or `mod` line named for h264, h265, hevc or vp8.
- Track upstream: `node scripts/cros-codecs-upstream.mjs <version> [--diff]` downloads a newer
  version into `archive/`, prints its licence and age, and shows what a re-trim would change. Run
  it at each 6x plan revision and before release. The owner of the copy is the media sub-project.
- Parser fixes found by Finisher (fuzzing, plan Task 8) are listed in `PATCHES.md`.
