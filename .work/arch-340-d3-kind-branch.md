# arch-340-d3-kind-branch (#340)

Goal: D3's kind in tx.commit's dedupe; kind and branch in reprobe's and matte's replays.
Status: store kind check + tests; TS helpers (idem-author.ts), reprobe, matte (RPC + job) + tests.
Parked-branch files touched (smallest additive edits): media.look.ts (resolveBranch passed to the
  matte kind), asset-reprobe.test.ts (one appended test); new tests in media-idem-scope.test.ts.
Next step: full set, Codex review, land; file follow-up: matte job dedupe key ignores branch.
Blockers/questions: none.
Last verification: fin-store idem_* + lib ok; vitest media-idem-scope, asset-reprobe, media-matte ok; tsc ok.
