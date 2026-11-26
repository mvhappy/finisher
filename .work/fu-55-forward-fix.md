# fu-55-forward-fix

Goal: the re-check's findings on the landed #55 code: adopt a landed claim only under the
server-data lock on local server data; F6's hidden-claim limit documented; busy renames retried.
Status: review fixes applied (lock proves nothing off local storage; Windows busy renames are
already transient, the Unix-EACCES retry dropped; authority.rs and spec 4 updated).
Next step: land.
Blockers/questions: none (base gate check-worker-spawn from #364 is not this branch's).
Last verification: cargo test -p fin-store --features test-hooks (1325 pass); clippy clean.
