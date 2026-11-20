# arch-345-fin-node-index-split (#345)

Goal: `packages/fin-node/index.js` well under the 600-line cap; same public entry point, no
behaviour change.
Status: split by area into `journal.js` (typed by the existing `journal.d.ts`), `fonts.js`,
  `private-fs.js`, `probe.js`, `test-hooks.js`; index.js 599 -> 296 lines, re-exports them.
  `index.d.ts` unchanged. Export header lines (edited by parked sp8c-v2, sp6b2) untouched:
  `git merge-tree` with sp8c-v2, sp6b2, u2-s1, sp6e-j shows no conflict in fin-node.
  Guard `test/exports.test.ts`: the 93 export names by kind (fails when one is dropped).
Next step: land.
Blockers/questions: none.
Last verification (2026-11-20): export surface identical before/after; Codex review: no
  blockers, both suggestions taken. Full set: gates 0; pnpm test 339 files pass; clippy 0;
  cargo test --workspace 5383 pass, 1 unrelated flake (#348, passes alone 3/3).
