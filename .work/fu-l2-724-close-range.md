# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: integration re-merged at 3bfd13fa8 (#789 + #790), `seen_judge::step` keeps #789's
per-position rule and `Plan::range` (lane C 10033); close seed 52 pinned; 10033's optional
items 1-3 done; #43's DETAIL_KEYS gap fixed. Awaiting lane C's short delta re-check. Not merged.

Next step: on lane C's OK, land into sp4c-edit-breadth: move the skew client pin to the landing
merge's first parent (`check-skew-pin --mainline`); re-check REAL_SCHEMA_VERSION (10 on
integration) and DB step m0015 are still free.

Blockers/questions: none open.

Last verification (f4238cb99): fin-core, fin-store, fin-errors pass; fin catalogue_details,
cli_transcript, rpc_contract, every_client_op; close runner seeds 1-700 x 4096 (386 included),
measure_closes 1-700, measure_shares 1-200 all pass; clippy, fmt, gates, skew-pin --mainline.
