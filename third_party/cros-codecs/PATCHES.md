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
parser's drop length, comes from Task 7, and the sixth to tenth (the tile group's bounds, an
operating point with no spatial layer, a frame size from an empty slot, the warp shear's
products, a frame OBU shorter than its header) from Task 8's fuzzing; all six land with Task 8.
The eleventh to thirteenth (a show-existing key frame's order hint, non-uniform tiles past 64,
the global motion parameters) come from the Task 8 review and its tests, the fourteenth (a frame
id difference below zero) from Task 12's `dxva_fill` fuzz target.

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
- `src/codec/av1/parser.rs` — 6. **Tile group bounds.** `parse_tile_group_obu` took a tile
  group with no frame header before it as a frame of 0 tiles and computed `tg_end` as `0 - 1`;
  it subtracted each tile's size from the bytes left without checking (a size past the group
  overflowed, or wrapped and was unwrapped later), and indexed the tile starts with an
  unchecked `tg_end`. A tile group without a frame header, a range outside the frame's tiles
  (`tg_start > tg_end` or `tg_end >= NumTiles`, AV1 6.10.1) and a size past the group are now
  errors. Found by the `stateless_av1` fuzz target in its first minute; the two inputs are its
  regression seeds (`crates/fin-codecs/fuzz/regressions/stateless_av1/`). Test:
  `tile_group_bounds_refused`.
- `src/codec/av1/parser.rs` — 7. **An operating point with no spatial layer.**
  `highest_operating_point` returns `FloorLog2(operating_point_idc >> 8)`, whose helper asserts
  its argument is not 0: a sequence header whose chosen operating point names temporal layers
  but no spatial layer (`idc` 0x001–0x0ff) panicked there. `choose_operating_point` (called
  for operating point 0 by every sequence header) now refuses such an `idc`. Found by the
  `stateless_av1` fuzz target; its input is a regression seed. Test:
  `operating_point_without_spatial_layer_refused`.
- `src/codec/av1/parser.rs` — 8. **A frame size from an empty reference slot.**
  `frame_size_with_refs` copied the size of the slot `found_ref` names; a slot no frame has
  filled gives 0 × 0, and `parse_tile_info` then divided by the frame's 0 superblock columns. A
  reference size of 0 is now an error (AV1 7.20: the slot must be valid). Found by the
  `stateless_av1` fuzz target; its input is a regression seed. Test:
  `frame_size_from_empty_reference_refused`.
- `src/codec/av1/parser.rs` — 9. **The warp shear in 64 bits.** `setup_shear` multiplied
  `warpParams[3] * warpParams[4] * divFactor` in `i32` (an overflow on hostile global motion
  parameters) and truncated gamma's product to `i32` before rounding; AV1 7.11.3.6 (and libaom)
  compute both in 64 bits. Both are now `i64`, rounded then clamped (gamma to the spec's
  −32768, where upstream had −32678), and a product past `i64` is an error. Found by the
  `stateless_av1` fuzz target; its input is a regression seed. Test:
  `warp_shear_products_in_64_bits`.
- `src/codec/av1/parser.rs` — 10. **A frame OBU shorter than its header.** While a frame
  header is pending (after a frame header OBU, before the frame's last tile group),
  `parse_frame_header_obu` returns that header's copy, and `parse_frame_obu` sliced the frame
  OBU's payload at the copy's `header_bytes`, another OBU's length: a shorter payload panicked.
  It is now an error. Found by the `stateless_av1` fuzz target; its input is a regression seed.
  Test: `frame_obu_shorter_than_its_header_refused`.
- `src/codec/av1/parser.rs` — 11. **A show-existing key frame's order hint.** The
  show-existing branch never read `order_hint` and `load_reference_frame` did not load it, so
  `ref_frame_update` saved order hint 0 into all eight slots; AV1 7.21 sets `OrderHint =
  RefOrderHint[frame_to_show_map_idx]`. Later frames then took wrong `OrderHints`, sign biases,
  skip-mode frames and `set_frame_refs` choices (with a small `OrderHintBits`, a slot's hint 0
  even reads as a backward reference). `load_reference_frame` now loads it. Found by the Task 8
  review. Test: `show_existing_key_loads_order_hint`.
- `src/codec/av1/parser.rs` — 12. **Non-uniform tiles past 64 columns or rows.**
  `parse_tile_info` read one width per tile column while columns were left, and wrote
  `mi_col_starts` and `width_in_sbs_minus_1` (and the rows' arrays) past their 64 entries: a
  frame wider or taller than 64 superblocks in one-superblock tiles panicked. AV1 5.9.15 reads
  while `i < MAX_TILE_COLS` (`MAX_TILE_ROWS`); more is now an error. Found by the Task 8 review;
  its input is a regression seed (`non-uniform-tiles-past-64-columns`). Test:
  `non_uniform_tiles_past_64_refused`.
- `src/codec/av1/reader.rs` — 13. **Global motion parameters**, with the parser half below.
  Two upstream bugs decoded valid streams' global motion wrongly: `decode_subexp` returned its
  final `ns()` value without `+ mk` (AV1 5.9.26), and the parser's `setup_past_independence`
  set `PrevGmParams` for `LAST..ALTREF` exclusive and parameters `0..5` exclusive, leaving
  ALTREF's and every parameter 5's defaults at 0 instead of the identity (AV1 7.20). Both now
  follow the spec. Found by the Task 8 review's warp shear test, whose parameters did not read
  back. Test: `global_motion_params_read_back`.
- `src/codec/av1/parser.rs` — 13 (parser half): `parse_global_motion_params`'s
  `setup_past_independence` ranges, as above.
- `src/codec/av1/parser.rs` — 14. **A frame id difference below zero.** With
  `frame_id_numbers_present_flag`, `parse_uncompressed_frame_header` computed `DiffFrameID` for a
  current id not above the previous one as `(1 << idLen) + current_frame_id - prev_frame_id` in
  `u32`: a previous id at or past `(1 << idLen) + current_frame_id` (a frame of an earlier
  sequence header with longer ids) went below zero, a panic with overflow checks and a wrapped,
  accepted difference without. It is now an error, as an out-of-range difference already was.
  Found by the `dxva_fill` fuzz target (6B-2 Task 12) in its first minute; its input is a
  regression seed of `dxva_fill` and `stateless_av1`. Test: `frame_id_difference_below_zero_refused`.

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
  workspace's `log`, capping the level in release builds); `publish = false`; no `[lints]` table
  (upstream's `unexpected_cfgs` entry restates rustc's default).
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
