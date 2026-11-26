# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: lane C's 9921 handled (linked member on the closed track, `Plan::range` pins, #720 sites
under a breaking last step); integration re-merged at bdf72b92d. Awaiting lane C's delta
re-check. Not merged.

Next step: lane C delta re-check. If #789 lands first: keep its per-position rule, drop
`Plan::range` (`seen_judge` step, `seen_reads::Plan::range`), keep the seed-10 pins, unskip 386
(trial merge: conflicts only in seen_judge.rs/seen_reads.rs, pins pass). At landing, move the
skew client pin to the landing merge's first parent (`check-skew-pin --mainline`); re-check
REAL_SCHEMA_VERSION (10 on integration) and DB step m0015 are still free.

Blockers/questions: none open. fin-errors `every_raised_code_has_a_row` fails on integration
too (#790, not this branch).

Last verification (see the #724 comment for this head): fin-core, fin-store pass; fin-errors
passes but #790's test; fin catalogue_details, cli_transcript, rpc_contract, every_client_op;
the six #720 sites; close runner seeds 1-700 x 4096 (lane C's PROPTEST_RNG_SEED scheme, 386
skipped) and measure_closes 1-700 (only 111, #789's); measure_shares 1-200; clippy, fmt, gates.
