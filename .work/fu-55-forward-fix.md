# fu-55-forward-fix

Goal: the re-check's findings on the landed #55 code: adopt a landed claim only under the
server-data lock; F6's hidden-claim limit documented; PermissionDenied renames retried.
Status: built; tests in crates/fin-store/tests/lease_torn.rs.
Next step: review and merge.
Blockers/questions: base gate check-worker-spawn fails on crates/fin-workers/src/test_alone.rs
(from #224, not #55 code).
Last verification: cargo test -p fin-store; pnpm gates.
