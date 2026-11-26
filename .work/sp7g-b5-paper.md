# sp7g-b5-paper

Goal: 7G Task 5, paper edits in `fin apply` (Gitea #684), landed into sp4c-edit-breadth.

## Status
- Moved from pc-worker-ubuntu (overloaded) to worker1. Nothing here was compiled or run yet.
- Tests: `crates/fin/tests/cli_apply_paper.rs` (the six Task 5 tests), `apply_spec_tests.rs` (paper envelope), `apply_paper_tests.rs`, `analysis_read_tests.rs`.
- Code: `apply_spec.rs` (`Edit::Paper`, envelope), `apply_paper.rs` (plan via find_quote/paper_edit, `missing` fix naming `fin transcript <clip>`), `apply.rs` (wiring, `paper_schema`), `analysis_read.rs` (paged fetch + validate).
- Docs drafted: spec 7 revision 16 (§1.4 row, §11.2, §11.3 D5/D7/D8, §29 intro, §29.2 item 1); e2e workspace step 11 skip reason reworded (no analyzer yet).

## Next step
- 8C Task 20a landed at af23deda4 with `crates/fin/src/transcripts.rs` `fetch()` and `commands::transcript::paper_out`: merge integration, then drop `analysis_read.rs` (+ its tests, `mod` in main.rs) and use `transcripts::fetch()`; reuse `paper_out` for the paper echo if it fits.
- Red run: the new tests must fail on the base (park apply*.rs changes, run `cargo test -p fin --test cli_apply_paper`), then green.
- Targeted checks (task brief), 7G plan Task 5 tick + dated As-built note, Opus 5.5 review, land.
- Mutants to run by hand: quote resolved against another clip's transcript (wrong asset) -> paper_quote_not_found_is_apply_invalid; analysis started from apply -> paper_without_transcript_fix_names_fin_transcript.

## Blockers/questions
- none

## Last verification
- none (build never finished on pc-worker-ubuntu: host load ~55)
