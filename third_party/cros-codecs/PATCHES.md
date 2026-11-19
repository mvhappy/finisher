# Finisher changes to the trimmed copy

The copy is `scripts/trim-cros-codecs.mjs`'s output over the pinned tarball (`UPSTREAM.md`).
`scripts/check-cros-codecs-trim.mjs` (in `pnpm gates`) fails when a file differs from `MANIFEST`
and is not listed under "Patches" below. A fix to the parsers goes in here as a listed patch with
its reason, never silently (6B-2 plan, Global Constraints: untrusted bitstreams).

## Patches

One item per patch: a backticked path relative to this directory, then the reason and the test
that holds it. A re-trim overwrites the files: re-apply each patch afterwards (each is marked in
the source with a `Finisher patch` comment). The AV1 parser's three come from the 6B-2 software
spike (Task 3), the VP9 one from the Task 5 review; all land with Task 5. The fifth, the AV1
parser's drop length, comes from Task 7 and lands with Task 8.

- `src/codec/av1/parser.rs` — three changes:
  1. **Tile column bounds.** `parse_tile_group_obu` filled each `Tile`'s `mi_col_start` and
     `mi_col_end` from `mi_row_starts`; they now read `mi_col_starts`. Upstream's bounds are
     wrong for every frame whose tile columns differ from its tile rows (any frame wider than
     tall with one tile). Test: `crates/fin-codecs/tests/cros_patches.rs`
     `tile_info_columns_read_column_starts`.
  2. **Film grain point counts.** `parse_film_grain_parameters` did not bound `num_y_points`
     (AV1 6.8.20: at most 14) or `num_cr_points` (at most 10; `num_cb_points` was checked);
     larger counts are now an error, so the DXVA filling (Task 12), whose arrays have 14 and 10
     entries, never sees them. Test: `film_grain_point_counts_refused`.
  3. **Low-overhead OBUs only.** `read_obu` probed the first data for Annex B framing and could
     switch the whole stream to it (an MP4 or WebM AV1 track is low-overhead, spec §6.1); the
     probe is off (`Parser::default()` sets `should_probe_for_annexb` to `false` and nothing sets
     it again; the unreachable probe code stays, keeping the diff small), and the two
     `assert!`s that hostile input reached (an OBU without `obu_has_size_field`, a set
     `obu_reserved_1bit`) are errors. Finisher's framing checks refuse both before the parser
     (`fin-codecs` `stateless/guard.rs`); the patch keeps the parser safe on its own. Tests:
     `annex_b_probe_gone`, `obu_header_refusals_instead_of_asserts`.
- `src/codec/vp9/parser.rs` — 4. **VP9 segmentation feature values.** `parse_segmentation_params`
  read each `feature_value` with `read_bits_signed` (two's complement), where VP9 6.2.11 reads
  `f(bits)` unsigned and then a separate sign bit for the signed features: alt-Q 200 parsed as
  −56, alt-LF 40 as −24, reference frame 3 as −1, and the skip feature's zero bits underflowed
  (`num_bits - 1`, a panic in debug builds). It now reads `read_bits`. Found by the Task 5
  review. Test: `vp9_segmentation_feature_values_unsigned`.
- `src/codec/av1/parser.rs` — 5. **The length of a dropped OBU.** `read_obu` returned
  `ObuAction::Drop(n)` for an OBU outside operating point 0 (AV1 7.5, `drop_obu()`) with `n` the
  length of its header and size field only, so a caller skipping `n` bytes landed inside the
  dropped payload; `n` is now the whole OBU. An OBU whose `obu_size` runs past the data is an
  error before it is dropped or sliced (upstream skipped past the end, or panicked slicing).
  Found by Task 7, whose machine had skipped dropped OBUs by their own framing. Test:
  `dropped_obu_length_covers_the_whole_obu`.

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
