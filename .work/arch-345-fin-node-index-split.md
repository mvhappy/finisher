# arch-345-fin-node-index-split (#345)

Goal: `packages/fin-node/index.js` well under the 600-line cap; same public entry point, no
behaviour change.
Status: split by area into `journal.js` (typed by the existing `journal.d.ts`), `fonts.js`,
  `private-fs.js`, `probe.js`, `test-hooks.js`; index.js 599 -> 296 lines, re-exports them.
  `index.d.ts` unchanged. Export header lines (edited by parked sp8c-v2, sp6b2) untouched:
  `git merge-tree` with sp8c-v2, sp6b2, u2-s1, sp6e-j shows no conflict in fin-node.
  Guard `test/exports.test.ts`: the 93 export names by kind (fails when one is dropped).
Next step: full set, Codex review, land.
Blockers/questions: none.
Last verification: export surface (names, kinds, class statics and prototypes) identical
  before/after; `pnpm vitest run packages/fin-node/test` 20 files / 198 tests pass.
