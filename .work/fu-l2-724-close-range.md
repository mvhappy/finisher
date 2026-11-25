# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: implementation, tests, docs, schema 11 rebasing done; #728 note posted. Awaiting lane C
review (model, rebase, seen-rev). Not merged.

Next step: lane C review; before landing re-check integration's REAL_SCHEMA_VERSION (still 10 at
c6c2486e2); if it moved, take the next number and rebase step files/goldens/m0013.

Blockers/questions: none.

Last verification: cargo test -p fin-core (all; one golden fixed after), fin-store, fin-plugin-api,
fin-plugin-sdk, fin-wasm, fin-node pass; fin: only server-test guards (finisherd build absent
here) and the pre-existing catalogue_details PLUGIN_* keys fail; clippy -D warnings, fmt, tsc
(contracts, core-types, plugin-sdk, preview), skew pin/features checks, gates (56/56) pass.
