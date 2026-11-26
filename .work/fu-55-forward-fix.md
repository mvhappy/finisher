# fu-55-forward-fix

Goal: the re-check's findings on the landed #55 code: adopt a landed claim only under the
server-data lock; F6's hidden-claim limit documented; PermissionDenied renames retried.
Status: built; tests in crates/fin-store/tests/lease_torn.rs.
Next step: review and merge.
Blockers/questions: none (base gate check-worker-spawn fails on fin-workers test_alone.rs from #364;
reported there, not this branch's).
Last verification: cargo test -p fin-store (1324 pass); pnpm gates 56/57 (only the base check-worker-spawn).
