# arch-375-drop-group
Goal: #375 a review rejection over 4,096 origins is one store transaction (fin-store drop_many group).
Status: implemented; re-review B1 (retry matches each record to its chunk, argsHash required String) and B2 (close dropTxs) fixed; awaiting re-review and merge.
Next step: review the branch; merge into its target; close #375 citing the merge commit.
Blockers/questions: none.
Last verification: 2026-11-20 (after B1 round 2): cargo test -p fin-store (full), cargo test -p fin-node, clippy -D warnings, fmt; fin-node build + build:test; vitest reviews-* + fin-node history/journal-sources; finisherd typecheck; check-generated-types, check-file-size, git diff --check.
