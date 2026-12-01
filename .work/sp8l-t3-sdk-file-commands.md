# sp8l-t3-sdk-file-commands (#936, 8L Task 3)

Goal: SDK entry points for file commands (Rust + TS); apply review fixes.
Status: review fixes committed, NOT yet verified (moved to a less loaded host).
Next step: run `heavy` cargo test -p fin-plugin-sdk, clippy, plugin-sdk vitest + tsc; do the mutation proofs
  (floor not gated, rev not pinned, short input accepted, negative bytes, bad names, receipt/export checks); then commit and push.
Blockers/questions: none.
Last verification: first run (before test fixes): TS 9/9 green, clippy clean, Rust snapshot test failed on a bad fixture (fixed since, unrerun).
