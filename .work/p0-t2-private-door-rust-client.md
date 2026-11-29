# p0-t2-private-door-rust-client (P0 Task 2, #970)

Goal: fc §2.4 gate 3 in Rust and client code, and the content debts.

Status: commit 1 (Rust provenance module + conversions + migrated sites) and commit 2 (the gate's Rust rules, client crate, content debts, allow-list) done; gate clean on the tree, its tests 41/41; 13 of the 14 new tests fail against the T1 gate (test_only_rust_not_read passes trivially).

Next step: cargo clippy -p fin-plugin-api -p fin-registry -p fin-plugin-cli -p fin-plugin-test -p fin-node --all-targets -D warnings (cargo check of the first four passed); then land submit --task 970.

Blockers/questions: none.

Last verification: cargo test -p fin-plugin-api --test provenance 6/6; node --test scripts/check-private-door.test.mjs 41/41; node scripts/check-private-door.mjs clean; cargo check (fin-plugin-api, fin-registry, fin-plugin-cli, fin-plugin-test) ok.
