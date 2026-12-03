# gem-1061-storage-commit-flake

Goal: #1061, storage.test.ts without wall-clock latency bounds, review blockers 1-3 fixed.
Status: hold probes, NODE-3 floor guard, rebuild-stop probe written; not yet compiled or run.
Next step: build:test; prove each guard fails against its regression, then revert:
- export under the mutex: in export/mod.rs run `io.run()` inside `access.with` -> "the commit did not answer" fails fast, no hang
- 250 ms park: in fin-node with_store sleep 250 ms when Busy -> NODE-3 test fails its 8 s guard
- no cancel: drop `running.cancel.cancel()` in stop_seed_rebuild -> seed-rebuild test sees "built"
Then storage.test.ts 10x with FIN_STRICT_TIMING=1, then pnpm gates, all under heavy.
Blockers/questions: none.
Last verification: none yet.
