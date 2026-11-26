# fu-203-colrv1

Goal: #203: captions and text slots paint COLR colour glyphs (v1 paint graphs, v0 layers).
Status: built (fin-captions/src/colr/), TestColr generated test font, T0 goldens
(tests/golden/colr.json, native and wasm32-wasip1), RENDER_VERSION 5, spec 6 §11.4.
Next step: review and merge; then close #203 citing the merge commit.
Blockers/questions: none.
Last verification: fin-captions/fin-text/fin-testfonts tests; colr+emoji+raster on wasm32-wasip1; fin-compositor goldens; media-look vitest; pnpm gates (57).
