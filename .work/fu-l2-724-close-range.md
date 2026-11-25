# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: lane C re-check fixes in (LinkedMapped (a)/(b)); integration re-merged (#745, #746,
#578). Awaiting lane C re-check. Not merged.

Next step: lane C re-check. At landing, move the skew client pin to the landing merge's first
parent (`node scripts/check-skew-pin.mjs --mainline`); re-check integration's
REAL_SCHEMA_VERSION (10 at 9c02d7e10; if it moved, take the next number).

Blockers/questions: close runner seed 10 (4096 cases) still fails once in 200 seeds: bob
overwrite-moves c3 off the closed track before the base; the oracle's below-close trims c3's
head at the seen frame. Judge gap or oracle read-back: for lane C.

Last verification (9c02d7e10): cargo test fin-core, fin-store, fin-plugin-api, fin-wasm, fin
(test-hooks, server tests) pass; clippy clean but fin-wasm's result_large_err at
pending_rebase.rs:417 (no fin-wasm or CoreError change on the branch); fmt, skew checks,
gates 57/57.
