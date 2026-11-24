# l3-280-batch-b

## Goal
Triage and close what is doable on Linux of #280 (6B-2 Batch B open items).

## Status
| #280 bullet | State | Evidence |
|---|---|---|
| Cancel token to `FrameReader::set_cancel` | covered by #555 | Task 13 not landed; `FrameReader::set_cancel` exists, job kinds don't call it |
| Download deadline < session deadline | done | e9317ea54, 44c948b49, 81501737c; tests `download_deadline_shorter_than_session`, `stall_falls_back_to_the_next_decoder` |
| `Vp9Machine` with `Vp9Options { ref_scaling }` from caps | done | 81501737c (`d3d11va::open_local`); test `open_local_decodes_with_reference_scaling_and_the_download_deadline` |
| DXVA accepts empty slot on intra (bench) | covered by #553 | row 5 |
| T3 rows: global motion, superres, spatial layers, seq change, show-existing, VP9 refScaling | covered by #553 | row 3 names global motion only |
| `dxva_fill` fuzz target | done | 96613e932 (target, fuzz Cargo.toml, nightly.yml step) |
| Nightly fin-codecs fuzz steps on GitHub | blocked: CI paused | never run |
| `DecoderSession` clones whole `VideoTrack` | needs decision | MF fallback reads samples (`mf/replay.rs`); empty `SampleTable` is not enough |
| Shared `CARGO_TARGET_DIR` hygiene | done | 01e7745d6 (AGENTS.md disk hygiene rule) |
| #237 minor: trimmed `Cargo.toml` `[lints]` block | done here | 2ec3cdb51; `--verify` passes |

## Next step
Owner decision on `DecoderSession` memory (share the track via `Arc` vs keep the clone).

## Blockers/questions
- `DecoderSession` memory: sharing needs `DecoderConfig` or `FrameReader` to carry `Arc<VideoTrack>`.
- #553 row 3 should list superres, spatial layers, seq change, show-existing, VP9 refScaling.
- Close #280 once this branch merges and the memory item has an issue or a fix.

## Last verification
2026-11-24 at 2ec3cdb51: trim tests 12/12; `trim-cros-codecs.mjs --verify` ok; fin-codecs clippy
(with and without `testing`) clean; `cargo test -p fin-codecs --features testing` 299 passed;
`node scripts/gates.mjs` 53/53.
