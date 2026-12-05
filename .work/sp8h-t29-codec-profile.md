# sp8h-t29-codec-profile

Goal: plan 8H Task 29 (#1090): the `codec` profile for decoders (media §13.5) in `fin-plugin-test`, mapped in `lib.rs`, run against every built-in decoder in CI.

Status: implemented (`src/profiles/codec/`, `tests/codec_profile.rs` with `builtin.rs`, `fakes.rs`); CI step added; awaiting independent review, then `land submit`.

Next step: clippy -p fin-plugin-test --all-targets and -p fin-workers --features test-hooks; then review and land.

Blockers/questions:
- VP9 has no encoder in Finisher: its fixtures are the committed libvpx vectors (no new media).
- Platform decoders (VideoToolbox, Media Foundation) only print a notice under FIN_REQUIRE_PLATFORM_CODECS=0; unverified on macOS/Windows here.

Last verification: Linux x86_64: `cargo test -p fin-plugin-test` all green (codec_profile 13/13; dav1d, libvpx pass); fmt, file-size, crate-deps, ci-tests, action-pins gates green. Clippy not yet run (heavy held by the merge runner).
