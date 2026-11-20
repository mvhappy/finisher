# arch-340-d3-kind-branch (#340)

Goal: D3's kind in tx.commit's dedupe; kind and branch in reprobe's and matte's replays.
Status: store kind check + tests; TS helpers (idem-author.ts), reprobe, matte (RPC + job) + tests.
Parked-branch files touched (smallest additive edits): media.look.ts (resolveBranch passed to the
  matte kind), asset-reprobe.test.ts (one appended test); new tests in media-idem-scope.test.ts.
Next step: full set, land. Codex review: 2 test-coverage must-fixes, fixed (matte registration fixture, archived id via the real resolver).
Follow-up filed: #351 (matte job dedupe key).
Blockers/questions: none.
Last verification (8d28dc42): cargo test --workspace 604 ok + fin-workers flake (passes alone); clippy ok; pnpm test 343/345 + 2 flakes passing alone; gates 42/42; e2e ok.
