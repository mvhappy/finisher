# fu-203-colrv1

Goal: #203: captions and text slots paint COLR colour glyphs (v1 paint graphs, v0 layers).
Status: review fixes B1-B3, S1-S9, D1 built; goldens re-blessed (RENDER_VERSION 5).
(tests/golden/colr.json, native and wasm32-wasip1), RENDER_VERSION 5, spec 6 §11.4.
Next step: review and merge; then close #203 citing the merge commit.
Blockers/questions: none.
Last verification: fin-captions (79) + colr/emoji/raster on wasm32-wasip1; fin-compositor reference+caption; cache_key; media-look vitest 13/13; pnpm gates 56/57 (base check-worker-spawn only).
