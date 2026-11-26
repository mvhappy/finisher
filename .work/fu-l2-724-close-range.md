# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: seed-10 judge gap fixed (5895164ef); integration re-merged at 0f316f0dc; DB step is
m0015 (DB 15). Awaiting lane C's delta re-check. Not merged.

Next step: lane C delta re-check. At landing, move the skew client pin to the landing merge's
first parent (`node scripts/check-skew-pin.mjs --mainline`); re-check REAL_SCHEMA_VERSION (10 on
integration at 0f316f0dc) and the DB step number (U2 stage 3 also plans m0015: whoever lands
second renumbers).

Blockers/questions: none open. Note for the landing: fin-wasm clippy `result_large_err` at
pending_rebase.rs:417 is integration's (lane C, 2026-11-25).

Last verification (see the #724 comment for this head): fin-core, fin-store, fin-errors, fin
(catalogue_details, cli_transcript, rpc_contract, every_client_op) pass; close runner seeds
1-200 x 4096 and measure_shares seeds 1-200 x 4096 all pass; clippy, fmt, gates.
