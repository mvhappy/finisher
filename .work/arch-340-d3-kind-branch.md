# arch-340-d3-kind-branch (#340)

Goal: D3's kind in tx.commit's dedupe; kind and branch in reprobe's and matte's replays.
Status: store kind check + tests; TS helpers (idem-author.ts), reprobe, matte (RPC + job) + tests.
Parked-branch files touched (smallest additive edits): media.look.ts (resolveBranch passed to the
  matte kind), asset-reprobe.test.ts (one appended test); new tests in media-idem-scope.test.ts.
Next step: full set, land. Codex review: 2 test-coverage must-fixes, fixed (matte registration fixture, archived id via the real resolver).
Follow-up filed: #351 (matte job dedupe key).
Blockers/questions: none.
Last verification: fin-store idem_* + lib ok; vitest media-idem-scope, asset-reprobe, media-matte ok; tsc ok.
