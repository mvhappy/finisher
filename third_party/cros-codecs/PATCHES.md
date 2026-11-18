# Finisher changes to the trimmed copy

The copy is `scripts/trim-cros-codecs.mjs`'s output over the pinned tarball (`UPSTREAM.md`).
`scripts/check-cros-codecs-trim.mjs` (in `pnpm gates`) fails when a file differs from `MANIFEST`
and is not listed under "Patches" below. A fix to the parsers goes in here as a listed patch with
its reason, never silently (6B-2 plan, Global Constraints: untrusted bitstreams).

## Patches

None. (One item per patch: a backticked path relative to this directory, then the reason. A
re-trim overwrites the files: re-apply each patch afterwards.)

## Scripted edits

Applied by the trim script itself, each asserted to apply exactly once, so they are not hand
patches and need no entry above. Each is what the deletions of OD1/OD10 forced, or removes what
the copy must not carry:

- `src/lib.rs`: rewritten. Upstream's `lib.rs` declares the decoder, encoder, backend and
  device modules (all deleted) and frame-format helpers the parsers do not use; the copy declares
  `bitstream_utils` and `codec` only, with `#![allow(dead_code)]` for the bit-reader and writer
  helpers that only the deleted modules used.
- `Cargo.toml`: rewritten. No features, no optional dependencies, no dev-dependencies or
  examples; `log` without `release_max_level_debug` (upstream's setting unified over the whole
  workspace's `log`, capping the level in release builds); `publish = false`.
- `src/codec.rs`: the `h264`, `h265` and `vp8` module declarations removed; an intra-doc link to
  the deleted `decoder` module made plain text.
- `src/codec/av1.rs`: the `synthesizer` and `writer` modules removed (they write AV1 headers for
  upstream's encoder; the parser does not use them).
- `src/bitstream_utils.rs`: the two imports of the H.264 and H.265 NAL unit types, the
  `NalIterator` type and its H.264 and H.265 impls removed (the only code in this file that named
  those codecs), and the two imports only they used (`Cow`, `PhantomData`).
- `src/bitstream_utils.rs`, `src/codec/vp9/parser.rs`, `src/codec/av1/parser.rs`: the trailing
  `#[cfg(test)] mod tests` block removed (upstream's tests read test streams of unclear
  provenance, plan Decision 18; the streams are not part of the copy).
